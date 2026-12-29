//! A native window, real extension host, and a disposable project.
//! Run via cargo run --features smoke -- --smoke-test from the project root.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use futures_util::FutureExt as _;
#[path = "smoke/answers.rs"]
pub(super) mod answers;
#[path = "smoke/claude.rs"]
mod claude;
#[path = "smoke/modal.rs"]
mod modal;
pub(super) use modal::MessageProbe;
#[path = "smoke/source_control.rs"]
mod scm_test;
use gpui::{App, Bounds, Keystroke, TaskExt, WindowBounds, WindowOptions, px, size};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io::Write};
use zip::{ZipWriter, write::SimpleFileOptions};

pub(crate) static FAILED: AtomicBool = AtomicBool::new(false);

// Drive the same commands on both platforms, including GPUI's editor defaults.
// Send the event a keyboard would, with Shift folded into a symbol.
pub(super) fn keystroke(key: &'static str, cx: &App) -> Keystroke {
    let os = cx.platform_info().os;
    let key = match key {
        _ if os == gpui::OperatingSystem::Mac => key,
        "cmd-shift-z" => "ctrl-y",
        "ctrl-cmd-shift-right" => "alt-shift-right",
        "ctrl-cmd-shift-left" => "alt-shift-left",
        _ => &key.replace("cmd-", "ctrl-"),
    };
    let key = Keystroke::parse_with_os(key, os).unwrap();
    shifted::event(key, cx)
}

pub(super) fn sample_archive(path: &Path) {
    sample_archive_version(path, None);
}

fn sample_archive_version(path: &Path, version: Option<&str>) {
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/workbench-extension");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(dir.join("package.json")).unwrap()).unwrap();
    if let Some(version) = version {
        manifest["version"] = json!(version);
    }
    manifest["icon"] = json!("./art/icon.png");
    manifest["contributes"]["iconThemes"] = json!([{
        "id":"smoke-inspector", "label":"Inspector Icons", "path":"./art/icons.json"
    }]);
    let columns = std::env::var_os("CODE_GPUI_VIEW_COLUMNS_PROBE").is_some();
    if columns {
        manifest["main"] = json!("./columns.cjs");
    }
    let panel_icon = std::env::var_os("CODE_GPUI_PANEL_ICON_PROBE").is_some();
    if panel_icon {
        manifest["main"] = json!("./panel-icon.cjs");
    }
    let status = std::env::var_os("CODE_GPUI_STATUS_PROBE").is_some();
    if status {
        manifest["main"] = json!("./status.cjs");
    }
    let contributed = std::env::var_os("CODE_GPUI_CONTRIBUTED_ICONS_PROBE").is_some();
    if contributed {
        manifest["contributes"]["icons"] = json!({
            "probe-alias":{"description":"Alias","default":"probe-icon"},
            "probe-icon":{"description":"Custom glyph","default":{"fontPath":"art/font.ttf","fontCharacter":r"\ea60"}}
        });
        manifest["main"] = json!("./icon.cjs");
    }
    let product = contributed
        || std::env::var_os("CODE_GPUI_PRODUCT_ICONS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EDITOR_ACTIONS_PROBE").is_some();
    if product {
        manifest["contributes"]["productIconThemes"] = json!([{
            "id":"smoke-product", "label":"Vector Icons", "path":"./art/product.json"
        }]);
    }
    let readme = r#"# Document Inspector

<img src="https://example.org/overview.gif" width="880" alt="Review changes to your active document.">

<img src="./art/icon.png" width="20" height="20" alt="Inspector icon"> **Document Inspector**

Select a word and press **⇧⌘P** to see the available commands.

<sub>Use <kbd>⌘Z</kbd> to undo the edit.</sub>

<script>neverShow()</script>

## Examples

The code span `<sub>` stays literal.
"#;
    let mut put = |name: &str, bytes: &[u8]| {
        zip.start_file(format!("extension/{name}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    };
    put("package.json", &serde_json::to_vec(&manifest).unwrap());
    put("art/icon.png", crate::registry::details::TEST_PNG);
    if panel_icon {
        put("panel-icon.cjs", panel_icon_probe::MAIN);
        for (file, color) in [("art/day.svg", "#005fb8"), ("art/night.svg", "#ffc94d")] {
            put(file, panel_icon_probe::star(color).as_bytes());
        }
    }
    if columns {
        put("columns.cjs",br#"exports.activate=context=>{
            const {commands,window,workspace,Uri,ViewColumn}=require('vscode');
            let panel;
            const message = value=>window.showInformationMessage('Columns '+value);
            context.subscriptions.push(
                workspace.registerTextDocumentContentProvider('coltest',{provideTextDocumentContent:()=> 'Provider column'}),
                commands.registerCommand('gpui.inspectDocument',async action=>{
                    if(action==='file'){
                        const uri=Uri.joinPath(workspace.workspaceFolders[0].uri,'Cargo.toml');
                        const doc=await window.showTextDocument(uri,{viewColumn:ViewColumn.Four,preserveFocus:true});
                        return message('file '+doc.viewColumn+' active '+window.activeTextEditor.viewColumn);
                    }
                    if(action==='provider'){
                        const doc=await window.showTextDocument(Uri.parse('coltest:/example.txt'),{viewColumn:ViewColumn.Beside,preserveFocus:true});
                        return message('provider '+doc.viewColumn+' active '+window.activeTextEditor.viewColumn);
                    }
                    if(action==='panel'){
                        panel=window.createWebviewPanel('coltest','Columns',{viewColumn:ViewColumn.Nine,preserveFocus:true});
                        panel.webview.html='<main>Column Nine</main>';
                        context.subscriptions.push(panel);
                    }
                    if(action==='reveal') panel.reveal(ViewColumn.Beside,true);
                    if(action==='check') return message('panel '+panel.viewColumn+' active '+window.tabGroups.activeTabGroup.viewColumn);
                    if(action==='close') return message('close '+await window.tabGroups.close(window.tabGroups.all[1],true));
                })
            );
        };"#);
    }
    if status {
        put("status.cjs",br#"exports.activate=context=>{
            const {commands,window,StatusBarAlignment,ThemeColor}=require('vscode');
            const item=(side,priority,text,kind)=>{
                const s=window.createStatusBarItem(StatusBarAlignment[side],priority);
                s.text=text;
                s.backgroundColor=new ThemeColor('statusBarItem.'+kind+'Background');
                context.subscriptions.push(s);
                return s;
            };
            const late=item('Right',-10,'Last','warning');
            const first=item('Right',101.25,'$(check) Ready $(add)','error');
            const left=item('Left',5,'Left','warning');
            const token={};
            token.self=token;
            first.command={command:'gpui.statusClick',title:'Click',arguments:[token,42]};
            context.subscriptions.push(
                commands.registerCommand('gpui.inspectDocument',()=>{late.show();first.show();left.show();}),
                commands.registerCommand('gpui.statusClick',(arg,n)=>{
                    if(arg!==token||n!==42) throw new Error('Lost arguments');
                    late.hide(); left.dispose(); first.text='Confirmed';
                })
            );
        };"#);
    }
    if contributed {
        put(
            "icon.cjs",
            br#"exports.activate=context=>{
            const item=require('vscode').window.createStatusBarItem();
            item.text='$(probe-alias) Inspector';
            context.subscriptions.push(item,require('vscode').commands.registerCommand('gpui.inspectDocument',()=>item.show()));
        };"#,
        );
    }
    if product {
        put(
            "art/font.ttf",
            include_bytes!("../../assets/codicons/codicon.ttf"),
        );
        put("art/product.json",br#"{
            "fonts":[{"id":"base","src":[{"path":"font.ttf","format":"truetype"}]}],
            "iconDefinitions":{"files":{"fontCharacter":"\\ea60"},"search":{"fontId":"base","fontCharacter":"\\ea82"},
                "probe-icon":{"fontCharacter":"\\ea82"},
                "new-file":{"fontCharacter":"\\ea82"}, "error":{"fontCharacter":"\\ea60"}}
        }"#);
    }
    put(
        "art/icons.json",
        br#"{"iconDefinitions":{"sample":{"iconPath":"sample.svg"}},"file":"sample"}"#,
    );
    put("art/sample.svg",br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#36d69f"/></svg>"##);
    put("README.md", readme.as_bytes());
    put("ChangeLog.md",b"# Release history\n\n[Readme](./README.md)\n\n## 1.0.0\n\n![Inspector](./art/icon.png) Inspect your active document.\n");
    for file in ["extension.js", "plaintext.js"] {
        put(file, &fs::read(dir.join(file)).unwrap());
    }
    zip.finish().unwrap();
}

pub(crate) fn run(cx: &mut App) {
    #[cfg(windows)]
    real_input::ignore();
    std::thread::spawn(|| {
        let timeout = if std::env::var_os("CODE_GPUI_API_TESTS").is_some()
            || std::env::var_os("CODE_GPUI_COLOR_SAMPLES").is_some()
        {
            3600
        } else if std::env::var_os("CODE_GPUI_LIVE_REGISTRY").is_some() {
            360 // search and details each have an additional 30-second wait
        } else {
            300 // Allow for full-frame captures on slower macOS runners.
        };
        std::thread::sleep(Duration::from_secs(timeout));
        eprintln!("Workbench smoke test timed out");
        std::process::exit(1);
    });
    let project = tempfile::tempdir().unwrap();
    cx.set_global(recent::SmokeProfile(project.path().join("setup-history")));
    let root = workspace::canonicalize(project.path())
        .unwrap()
        .join("hello-world");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all("target/smoke").unwrap();
    if std::env::var_os("CODE_GPUI_WINDOWS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_PROFILES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_PROFILE_EXTENSIONS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EXTENSION_EVERYWHERE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EXTENSION_CLI_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_START_OPTIONS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEVELOPMENT_WINDOW_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_MISSING_EXTENSIONS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_APP_LINKS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SCENARIOS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_PROFILE_TRANSFER_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_WINDOW_ON_TOP_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_FILES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_ARRIVALS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_NAMED_LAYOUTS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_COPIED_FILES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_NOTEBOOK_DRAFTS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_PROFILE_FILES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SMALL_COMMANDS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_REMOTE_CHANGES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_REMOTE_CODE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_REMOTE_FOLDERS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_REMOTE_WORKSPACE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_REMOTE_SESSIONS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_REMOTE_WINDOWS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_TERMINAL_SESSIONS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_VIRTUAL_FOLDERS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_VIRTUAL_FILES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_VIRTUAL_HISTORY_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_VIRTUAL_TOOLS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_VIRTUAL_SEARCH_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_MIXED_FOLDERS_PROBE").is_some()
    {
        return windows::probe::run(project, cx);
    }
    let file = root.join("notes.txt");
    fs::write(&file, "abc 😀  \n").unwrap();
    fs::write(root.join("src/main.rs"), include_str!("../main.rs")).unwrap();
    fs::write(root.join("Cargo.toml"), include_str!("../../Cargo.toml")).unwrap();
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    if std::env::var_os("CODE_GPUI_ROUTING_PROBE").is_some() {
        let launch = routing::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PANEL_POSITION_PROBE").is_some() {
        let launch = panel_position::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MOVE_VIEWS_PROBE").is_some() {
        let launch = view_locations::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EDITOR_TERMINAL_PROBE").is_some() {
        let launch = terminals::editor::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_PROFILES_PROBE").is_some() {
        let launch = terminals::profiles::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_SETTINGS_PROBE").is_some() {
        let launch = settings::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_MERGE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_GIT_RENAME_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_GIT_MERGE_DELETE_PROBE").is_some()
    {
        let launch = git_merge_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MERGE_EDITOR_PROBE").is_some() {
        let launch = merge_editor_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MERGE_MARKS_PROBE").is_some() {
        let launch = merge_marks_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MERGE_SIDES_PROBE").is_some() {
        let launch = merge_sides_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_PARTIAL_PROBE").is_some() {
        let launch = git_partial_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_ACTIONS_PROBE").is_some() {
        let launch = git_actions_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_LISTS_PROBE").is_some() {
        let launch = git_lists_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_SELECTION_PROBE").is_some() {
        let launch = explorer_selection::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_VIEWS_PROBE").is_some() {
        let launch = explorer_views::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_QUICK_ACCESS_PROBE").is_some() {
        let launch = quick_access_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FIND_PROBE").is_some() {
        let launch = find_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_THEMES_PROBE").is_some() {
        let launch = themes_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SELECTING_PROBE").is_some() {
        let launch = selecting_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEXT_DRAG_PROBE").is_some() {
        let launch = text_drag_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_SYSTEM_DRAG_PROBE").is_some() {
        let launch = system_drag_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SLOW_SAVES_PROBE").is_some() {
        let launch = slow_saves_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PARTS_PROBE").is_some() {
        let launch = parts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_ARRANGE_PROBE").is_some() {
        let launch = arrange_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CARDS_PROBE").is_some() {
        let launch = cards_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTIFICATIONS_PROBE").is_some() {
        let launch = notifications_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_RESTRICTED_PROBE").is_some() {
        let launch = restricted_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WINDOW_OPTIONS_PROBE").is_some() {
        let launch = window_options_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SPEED_RUN").is_some() {
        let launch = speed_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_EDITORS_PROBE").is_some() {
        let launch = extension_editors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_PAGES_PROBE").is_some() {
        let launch = extension_pages_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_SHELLS_PROBE").is_some() {
        let launch = extension_shells_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FILE_MARKS_PROBE").is_some() {
        let launch = file_marks_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_TREES_PROBE").is_some() {
        let launch = extension_trees_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TREES_PROBE").is_some() {
        let launch = trees_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_STICKY_TREES_PROBE").is_some() {
        let launch = sticky_trees_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LISTS_PROBE").is_some() {
        let launch = lists_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LIST_BARS_PROBE").is_some() {
        let launch = list_bars_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TREE_FINDING_PROBE").is_some() {
        let launch = tree_finding_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CRUMBS_PROBE").is_some() {
        let launch = crumbs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_VIEW_CONTAINERS_PROBE").is_some() {
        let launch = view_containers_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if ["PANEL_CONTAINERS", "MOVE_CONTAINERS", "DRAG_CONTAINERS"]
        .iter()
        .any(|name| std::env::var_os(format!("CODE_GPUI_{name}_PROBE")).is_some())
    {
        let launch = panel_containers_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_HIDDEN_BUTTONS_PROBE").is_some() {
        let launch = hidden_buttons_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_ROW_BUTTONS_PROBE").is_some() {
        let launch = row_buttons_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_VIEW_MENUS_PROBE").is_some() {
        let launch = view_menus_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SCM_MENUS_PROBE").is_some() {
        let launch = scm_menus_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEBUG_MENUS_PROBE").is_some() {
        let launch = debug_menus_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_VIEW_KEYS_PROBE").is_some() {
        let launch = view_keys_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPOSING_PROBE").is_some() {
        let launch = pairs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LINKED_EDITING_PROBE").is_some() {
        let launch = linked_editing_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_BUILTIN_VIEWS_PROBE").is_some() {
        let launch = builtin_views_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_INNER_VIEWS_PROBE").is_some() {
        let launch = inner_views_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PLAYGROUND_PROBE").is_some() {
        let launch = playground_probe::launch();
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WALKTHROUGHS_PROBE").is_some() {
        let launch = walkthroughs_probe::launch();
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_VIEWS_WELCOME_PROBE").is_some() {
        let launch = views_welcome_probe::launch();
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARISONS_PROBE").is_some() {
        let launch = comparisons_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DIFF_WORDS_PROBE").is_some() {
        let launch = diff_words_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DIFF_SELECTION_PROBE").is_some() {
        let launch = diff_selection_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARED_SIDES_PROBE").is_some() {
        let launch = compared_sides_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARED_READING_PROBE").is_some() {
        let launch = compared_reading_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MOVED_PAGES_PROBE").is_some() {
        let launch = moved_pages_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DIFF_MOVES_PROBE").is_some() {
        let launch = diff_moves_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DIFF_SPLIT_PROBE").is_some() {
        let launch = diff_split_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FILE_LIST_PROBE").is_some() {
        let launch = file_list_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DIFF_VIEWER_PROBE").is_some() {
        let launch = diff_viewer_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_TEXTS_PROBE").is_some() {
        let launch = comparison_texts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_ORIGINAL_PROBE").is_some() {
        let launch = comparison_original_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_EDITING_PROBE").is_some() {
        let launch = comparison_editing_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PROPOSALS_PROBE").is_some() {
        answers::install(cx);
        let launch = proposals_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SIDE_COMMENTS_PROBE").is_some() {
        let launch = side_comments_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LIST_MARKS_PROBE").is_some() {
        let launch = list_marks_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LIST_EDITING_PROBE").is_some() {
        let launch = list_editing_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_HIDING_PROBE").is_some() {
        let launch = comparison_hiding_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_SCOPES_PROBE").is_some() {
        let launch = comparison_scopes_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MULTI_DIFF_PROBE").is_some() {
        let launch = multi_diff_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CONFORM_PROBE").is_some() {
        let launch = conform_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SECOND_EDITOR_PROBE").is_some() {
        let launch = second_editor_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WINDOW_TEXTS_PROBE").is_some() {
        let launch = window_texts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CHANGES_VIEW_PROBE").is_some() {
        let launch = changes_view_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_COMMITS_PROBE").is_some() {
        let launch = git_commits_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_FINDING_PROBE").is_some() {
        let launch = git_finding_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_ASKING_PROBE").is_some() {
        let launch = git_asking_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_API_PROBE").is_some() {
        let launch = git_api_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_START_PROBE").is_some() {
        let launch = git_start_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_DETAILS_PROBE").is_some() {
        let launch = git_details_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_ARTIFACTS_PROBE").is_some() {
        let launch = git_artifacts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_TOGETHER_PROBE").is_some() {
        let launch = git_together_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_CARDS_PROBE").is_some() {
        let launch = git_cards_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_COMPARE_PROBE").is_some() {
        let launch = git_compare_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_SYNC_PROBE").is_some() {
        let launch = git_sync_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REPOSITORIES_PROBE").is_some() {
        let launch = repositories_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WORKING_SETS_PROBE").is_some() {
        let launch = working_sets::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SCM_GRAPH_PROBE").is_some() {
        let launch = scm_graph::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_QUICK_DIFF_PROBE").is_some() {
        let launch = quick_diff_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_KEYS_PROBE").is_some() {
        let launch = notebook_cells_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CASES_PROBE").is_some() {
        let launch = notebook_cases_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_JUPYTER_PROBE").is_some() {
        let launch = jupyter_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_IMAGE_DIFFS_PROBE").is_some() {
        let launch = image_diffs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PAGE_DIFFS_PROBE").is_some() {
        let launch = page_diffs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SIDE_SETTINGS_PROBE").is_some() {
        let launch = side_settings_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PDF_PROBE").is_some() {
        let launch = pdf_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PLAYER_DIFFS_PROBE").is_some() {
        let launch = player_diffs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PLAYERS_PROBE").is_some() {
        let launch = players_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CAROUSEL_PROBE").is_some() {
        let launch = carousel_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_IMAGES_PROBE").is_some() {
        let launch = images_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_PATHS_PROBE").is_some() {
        let launch = notebook_paths_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_OWN_NOTEBOOKS_PROBE").is_some() {
        let launch = own_notebooks_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FILES_PROBE").is_some() {
        let launch = notebook_files_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FOLLOWS_PROBE").is_some() {
        let launch = notebook_follows_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FIND_PROBE").is_some() {
        let launch = notebook_find_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_INTERACTIVE_PROBE").is_some() {
        answers::install(cx);
        let launch = interactive_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REPL_PROBE").is_some() {
        answers::install(cx);
        let launch = repl_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_VARIABLES_PROBE").is_some() {
        let launch = notebook_variables_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FORMAT_PROBE").is_some() {
        let launch = notebook_format_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_AUTO_SAVES_PROBE").is_some() {
        let launch = auto_saves_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_COMPARE_PROBE").is_some() {
        let launch = notebook_compare_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_LAYOUT_PROBE").is_some() {
        let launch = notebook_layout_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FOLDS_PROBE").is_some() {
        let launch = notebook_folds_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_PEEK_PROBE").is_some() {
        let launch = notebook_peek_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_DEBUG_PROBE").is_some() {
        let launch = notebook_debug_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_COLORS_PROBE").is_some() {
        let launch = notebook_colors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_TYPING_PROBE").is_some() {
        let launch = notebook_typing_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_PASTE_PROBE").is_some() {
        let launch = notebook_paste_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_LONG_PROBE").is_some() {
        let launch = notebook_long_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_TALL_PROBE").is_some() {
        let launch = notebook_tall_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_UNDO_PROBE").is_some() {
        let launch = notebook_undo_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CURSORS_PROBE").is_some() {
        let launch = notebook_cursors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_OUTPUTS_PROBE").is_some() {
        let launch = notebook_outputs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_EDITORS_PROBE").is_some() {
        let launch = notebook_editors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_WINDOWS_PROBE").is_some() {
        let launch = notebook_windows_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_LOOK_PROBE").is_some() {
        let launch = notebook_look_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_OUTLINE_PROBE").is_some() {
        let launch = notebook_outline_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DIAGRAMS_PROBE").is_some() {
        let launch = diagrams_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FORMULAS_PROBE").is_some() {
        let launch = formulas_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CELL_LINKS_PROBE").is_some() {
        let launch = cell_links_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_UNOPENED_PROBE").is_some() {
        let launch = unopened_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_CONNECTION_PROBE").is_some() {
        let launch = remote_connection_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EXPLORER_PROBE").is_some() {
        let launch = remote_explorer_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EXTENSIONS_PROBE").is_some() {
        let launch = remote_extensions_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_HISTORY_PROBE").is_some() {
        let launch = remote_history_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SNIPPETS_PROBE").is_some() {
        let launch = remote_snippets_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_REFACTOR_PROBE").is_some() {
        let launch = remote_refactor_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_JUMPS_PROBE").is_some() {
        let launch = remote_jumps_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_PORTS_PROBE").is_some() {
        let launch = remote_ports_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_DEBUG_PROBE").is_some() {
        let launch = remote_debug_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_DEBUGGERS_PROBE").is_some() {
        let launch = remote_debuggers_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SEARCH_PROBE").is_some() {
        let launch = remote_search_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_TASKS_PROBE").is_some() {
        let launch = remote_tasks_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SUGGESTIONS_PROBE").is_some() {
        let launch = remote_suggestions_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EXTENSION_SHELLS_PROBE").is_some() {
        let launch = remote_extension_shells_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_TERMINALS_PROBE").is_some() {
        let launch = remote_terminals_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_INSTALLS_PROBE").is_some() {
        let launch = remote_installs_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_UPDATES_PROBE").is_some() {
        let launch = remote_updates_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_GIT_PROBE").is_some() {
        let launch = remote_git_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_FOLDER_PROBE").is_some() {
        let launch = remote_folder_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CUSTOM_RESTORE_PROBE").is_some() {
        let launch = custom_restore_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EDITORS_PROBE").is_some() {
        let launch = remote_editors_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_NOTEBOOKS_PROBE").is_some() {
        let launch = remote_notebooks_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_DROPS_PROBE").is_some() {
        let launch = remote_drops_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_RENDERERS_PROBE").is_some() {
        let launch = remote_renderers_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_MEDIA_PROBE").is_some() {
        let launch = remote_media_probe::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SETTINGS_PROBE").is_some() {
        let launch = remote_settings_probe::launch(&root, cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_FILES_PROBE").is_some() {
        let launch = settings::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_COMMANDS_PROBE").is_some() {
        let launch = settings::probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COLOR_THEMES_PROBE").is_some() {
        let launch = color_themes_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WINDOW_COLORS_PROBE").is_some() {
        let launch = window_colors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FILE_DIALOGS_PROBE").is_some() {
        let launch = file_dialogs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EDITOR_WINDOWS_PROBE").is_some() {
        let launch = editor_windows_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PAGE_WINDOWS_PROBE").is_some() {
        let launch = page_windows_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EVERY_WINDOW_PROBE").is_some() {
        let launch = every_window_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WINDOW_BARS_PROBE").is_some() {
        let launch = window_bars_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_LIMITS_PROBE").is_some() {
        let launch = extension_limits_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FACES_PROBE").is_some() {
        return open_probe(project, root.clone(), file, faces::launch(&root), cx);
    }
    if std::env::var_os("CODE_GPUI_FILE_EDITS_PROBE").is_some() {
        let launch = file_edits::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_API_TESTS").is_some() {
        let launch = api_tests::launch(cx);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COLOR_SAMPLES").is_some() {
        return open_probe(project, root, file, color_samples::launch(), cx);
    }
    if std::env::var_os("CODE_GPUI_RESTRICTED_EXTENSIONS_PROBE").is_some() {
        let launch = restricted_extensions_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WEB_EXTENSIONS_PROBE").is_some() {
        let launch = web_extensions_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEVELOPER_PROBE").is_some() {
        let launch = developer_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PART_HELPS_PROBE").is_some() {
        let launch = part_helps_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_ACCESSIBLE_VIEW_PROBE").is_some() {
        let launch = accessible_view_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SCREEN_READER_PROBE").is_some() {
        let launch = screen_reader_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SIGNALS_PROBE").is_some() {
        let launch = signals_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CONFLICT_ACTIONS_PROBE").is_some() {
        answers::install(cx);
        let launch = conflict_actions_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_EDITING_PROBE").is_some() {
        let launch = extension_editing_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CONFIGURATION_FILES_PROBE").is_some() {
        let launch = configuration_files_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_DEBUG_PROBE").is_some() {
        let launch = extension_debug_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_JS_DEBUG_PROBE").is_some() {
        let launch = js_debug_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_JS_PROFILE_PROBE").is_some() {
        let launch = js_profile_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SHARE_BUTTON_PROBE").is_some() {
        let launch = share_button_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PAGE_DEBUG_PROBE").is_some() {
        let launch = page_debug_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NPM_SCRIPTS_PROBE").is_some() {
        let launch = npm_scripts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PHP_PROBE").is_some() {
        let launch = php_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REFERENCES_VIEW_PROBE").is_some() {
        let launch = references_view_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LANGUAGES_PROBE").is_some() {
        let launch = languages_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_PAGE_PROBE").is_some() {
        let launch = settings_page_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SETTING_NOTES_PROBE").is_some() {
        let launch = setting_notes_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_ROWS_PROBE").is_some() {
        let launch = settings_rows_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_FACTS_PROBE").is_some() {
        let launch = settings_facts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SUBMODULES_PROBE").is_some() {
        let launch = submodules_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_OLD_SETTINGS_PROBE").is_some() {
        let launch = old_settings_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEFAULT_KEYS_PROBE").is_some() {
        let launch = default_keys_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_KEY_COMMANDS_PROBE").is_some() {
        let launch = key_commands_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_KEY_ARGUMENTS_PROBE").is_some() {
        let launch = key_arguments_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_KEY_PLACES_PROBE").is_some() {
        let launch = key_places_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SHORTCUTS_PAGE_PROBE").is_some() {
        let launch = shortcuts_page_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TITLE_BAR_PROBE").is_some() {
        let launch = title_bar_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TRUST_PAGE_PROBE").is_some() {
        let launch = trust_page_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TAB_FOCUS_PROBE").is_some() {
        let launch = tab_focus_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TAB_KEYS_PROBE").is_some() {
        let launch = tab_keys_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SMALL_REST_PROBE").is_some() {
        let launch = small_rest_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CHOSEN_TABS_PROBE").is_some() {
        let launch = chosen_tabs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TAB_OPTIONS_PROBE").is_some() {
        let launch = tab_options_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MODAL_EDITOR_PROBE").is_some() {
        answers::install(cx);
        let launch = modal_editor_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PASTE_CHOICES_PROBE").is_some() {
        let launch = paste_choices_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WINDOW_PARTS_PROBE").is_some() {
        let launch = window_parts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EDGE_CORNERS_PROBE").is_some() {
        let launch = edge_corners_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DOCS_PICTURES_PROBE").is_some() {
        let launch = docs_pictures_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SYSTEM_LOOK_PROBE").is_some() {
        let launch = system_look_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LANGUAGE_DETECTION_PROBE").is_some() {
        let launch = detection_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EDITOR_KIND_PROBE").is_some() {
        let launch = editor_kind_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CONDITIONS_PROBE").is_some() {
        let launch = conditions_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CONDITION_NAMES_PROBE").is_some() {
        let launch = condition_names_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EVERY_MENU_PROBE").is_some() {
        let launch = every_menu_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MENU_PLACES_PROBE").is_some() {
        let launch = menu_places_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_HALVES_PROBE").is_some() {
        let launch = halves_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DECORATION_HOVERS_PROBE").is_some() {
        let launch = decoration_hovers_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_HINT_PARTS_PROBE").is_some() {
        let launch = hint_parts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MENU_TABLE_PROBE").is_some() {
        let launch = menu_table_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EDITOR_MENUS_PROBE").is_some() {
        let launch = editor_menus_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MORE_EDITORS_PROBE").is_some() {
        let launch = more_editors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DECORATION_PLACES_PROBE").is_some() {
        let launch = decoration_places_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DECORATION_LOOKS_PROBE").is_some() {
        let launch = decoration_looks_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CONTROL_LETTERS_PROBE").is_some() {
        let launch = control_letters_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MAP_HEADERS_PROBE").is_some() {
        let file = root.join("src/main.rs");
        let launch = map_headers_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LINE_ENDS_PROBE").is_some() {
        let launch = line_ends_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WORD_WRAP_PROBE").is_some() {
        let launch = word_wrap_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SNOOZE_PROBE").is_some() {
        let launch = snooze_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FAR_TABS_PROBE").is_some() {
        let launch = far_tabs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_INLINE_EDITS_PROBE").is_some() {
        let launch = inline_edits_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LARGE_FILES_PROBE").is_some() {
        let launch = large_files_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LOOKALIKES_PROBE").is_some() {
        let launch = lookalikes_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LEFTOVERS_PROBE").is_some() {
        let launch = leftovers_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_KEYS_PROBE").is_some() {
        let launch = terminal_keys_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_SUGGEST_PROBE").is_some() {
        let launch = terminal_suggest_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_SIGNS_PROBE").is_some() {
        let launch = terminal_signs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_ENVIRONMENT_PROBE").is_some() {
        let launch = terminal_environment_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_ECHO_PROBE").is_some() {
        let launch = terminal_echo_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_PICTURES_PROBE").is_some() {
        let launch = terminal_pictures_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_TOOLS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_TERMINAL_WINDOWS_PROBE").is_some()
    {
        let launch = terminal_tools_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_LINKS_PROBE").is_some() {
        let launch = terminal_links_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_LOOK_PROBE").is_some() {
        let launch = terminal_look_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_START_PROBE").is_some() {
        let launch = terminal_start_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_MENUS_PROBE").is_some() {
        let launch = terminals::offers::probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_DRAG_PROBE").is_some() {
        let launch = terminals::moves::probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DRAGGING_PROBE").is_some() {
        let launch = dragging_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_POINTING_PROBE").is_some() {
        let launch = pointing_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_TOLD_PROBE").is_some() {
        let launch = terminals::state::probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_TABS_PROBE").is_some() {
        let launch = terminals::list::probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_COMMANDS_PROBE").is_some() {
        let launch = terminal_commands_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TAB_STOPS_PROBE").is_some() {
        let launch = pairs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WHITESPACE_PROBE").is_some() {
        let launch = pairs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PAIRS_PROBE").is_some() {
        let launch = pairs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TRACKING_PROBE").is_some() {
        let launch = tracking_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_AFTER_SUGGESTION_PROBE").is_some() {
        let launch = after_suggestion_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_BESIDE_LIST_PROBE").is_some() {
        let launch = beside_list_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COLORED_COPY_PROBE").is_some() {
        let launch = colored_copy_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COPYING_PROBE").is_some() {
        let launch = copying_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LINES_PROBE").is_some() {
        let launch = lines_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SCROLLING_PROBE").is_some() {
        let launch = scrolling_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FONTS_PROBE").is_some() {
        let launch = fonts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_BRACKET_COLORS_PROBE").is_some() {
        let launch = brackets_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_ACTION_LIST_PROBE").is_some() {
        let launch = action_list_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_OWN_FOLDS_PROBE").is_some() {
        let launch = own_folds_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_WRAP_COLUMN_PROBE").is_some() {
        let launch = wrap_column_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PLACED_CURSORS_PROBE").is_some() {
        let launch = placed_cursors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_TEXT_PROBE").is_some() {
        let launch = search_text_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_KEPT_PROBE").is_some() {
        let launch = search_kept_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_TEXT_LARGE_PROBE").is_some() {
        let launch = search_text_large_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_HOVERS_PROBE").is_some() {
        let launch = hovers_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COLOR_PICKER_PROBE").is_some() {
        let launch = colors_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_ACCOUNTS_PROBE").is_some() {
        let launch = accounts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SYSTEM_PROXY_PROBE").is_some() {
        let launch = system_proxy_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NO_KEYRING_PROBE").is_some() {
        let launch = no_keyring_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PROXY_AUTH_PROBE").is_some() {
        let launch = proxy_auth_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SITES_PROBE").is_some() {
        let launch = sites_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DISPLAY_LANGUAGE_PROBE").is_some() {
        let launch = display_language_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MENU_KEY_PROBE").is_some() {
        let launch = menu_key_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_KEY_MENUS_PROBE").is_some() {
        let launch = key_menus_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LINE_READING_PROBE").is_some() {
        let launch = line_reading_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TOOLBARS_PROBE").is_some() {
        let launch = toolbars_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REACH_PROBE").is_some() {
        let launch = reach_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REACH_BARS_PROBE").is_some() {
        let launch = reach_bars_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REACH_NOTEBOOK_PROBE").is_some() {
        let launch = reach_notebook_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PEEK_PROBE").is_some() {
        let launch = peek_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LAUNCHER_PROBE").is_some() {
        let launch = launcher_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DISASSEMBLY_PROBE").is_some() {
        let launch = disassembly_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MACHINE_PROBE").is_some() {
        let launch = machine_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_BREAKPOINTS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_POINT_MARKS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_VALUES_PROBE").is_some()
    {
        let launch = breakpoints_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEBUG_SESSION_PROBE").is_some() {
        let launch = debug_session_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEBUG_PARTS_PROBE").is_some() {
        let launch = debug_parts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEBUG_LINES_PROBE").is_some() {
        let launch = debug_lines_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_JSON_SCHEMAS_PROBE").is_some() {
        let launch = json_schemas::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TYPESCRIPT_PROJECTS_PROBE").is_some() {
        answers::install_all(cx);
        let launch = typescript_projects_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TYPESCRIPT_SETTINGS_PROBE").is_some() {
        answers::install_all(cx);
        let launch = typescript_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEXTS_PROBE").is_some() {
        let launch = texts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CELL_TEXTS_PROBE").is_some() {
        let launch = cell_texts_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SUGGESTIONS_PROBE").is_some() {
        let launch = suggestions_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_TAB_PROBE").is_some() {
        let launch = browser_tab_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    #[cfg(drawn_pages)]
    if std::env::var_os("CODE_GPUI_DRAWN_TABS_PROBE").is_some() {
        let launch = drawn_tabs_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_DEVICE_PROBE").is_some() {
        let launch = browser_device_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_RESTART_PROBE").is_some() {
        let launch = browser_site_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_SITE_PROBE").is_some() {
        let launch = browser_site_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_LOCAL_HISTORY_PROBE").is_some() {
        let launch = local_history_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_RENAME_CONFLICTS_PROBE").is_some() {
        let launch = rename_conflicts::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_LONG_PROBE").is_some() {
        let launch = search_long::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_CELLS_PROBE").is_some() {
        let launch = search_cells::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_VIEW_PROBE").is_some() {
        let launch = search_view::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_UNDO_PROBE").is_some() {
        let launch = explorer_undo::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_FILES_PROBE").is_some() {
        let launch = explorer_files::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EDITOR_NAVIGATION_PROBE").is_some() {
        let launch = editor_navigation::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_STICKY_PROBE").is_some() {
        let launch = sticky_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    let shortcuts = std::env::var_os("CODE_GPUI_SHORTCUTS_PROBE").is_some();
    if shortcuts {
        menus::shortcuts::probe::PROFILE
            .set(project.path().join("shortcut-profile"))
            .unwrap();
    }
    if shortcuts || std::env::var_os("CODE_GPUI_HISTORY_PROBE").is_some() {
        let launch = Launch::from_args([
            "--disable-extensions".into(),
            root.clone().into_os_string(),
            file.clone().into_os_string(),
        ])
        .unwrap();
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MINIMAP_PROBE").is_some() {
        let file = root.join("src/main.rs");
        let launch = minimap_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PROBLEMS_PROBE").is_some() {
        let launch = problems_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_PROBLEM_VIEWS_PROBE").is_some() {
        let launch = problem_views::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REFACTOR_PREVIEW_PROBE").is_some() {
        let launch = refactor_preview::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_UNDO_ALL_PROBE").is_some() {
        let launch = undo_all::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_UNDO_FILES_PROBE").is_some() {
        let launch = undo_files::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_MOVES_PROBE").is_some() {
        let launch = notebook_moves::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CLOSED_CELLS_PROBE").is_some() {
        let launch = closed_cells::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_MOVED_HISTORY_PROBE").is_some() {
        let launch = moved_history::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_OUTPUT_VIEWS_PROBE").is_some() {
        let launch = output_views::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TASK_COMMANDS_PROBE").is_some() {
        let launch = task_commands::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TASK_LOOKS_PROBE").is_some() {
        let launch = task_looks::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TASK_LIST_PROBE").is_some() {
        let launch = task_list::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_REPLACEMENT_PROBE").is_some() {
        let launch = replacement_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_FOLDER_TASKS_PROBE").is_some() {
        let launch = automatic_tasks_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TASK_CONFIG_PROBE").is_some() {
        let launch = configure_task_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_EXCLUDES_PROBE").is_some() {
        let launch = excludes_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SAVED_SEARCH_PROBE").is_some() {
        let launch = saved_search_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEXTMATE_PROBE").is_some() || textmate_probe::builtin() {
        let file = root.join(if textmate_probe::builtin() {
            "test.js"
        } else {
            "test.quartz"
        });
        let launch = textmate_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_RELATED_TESTS_PROBE").is_some() {
        let launch = related_tests_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEST_COMMANDS_PROBE").is_some() {
        let launch = test_commands_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEST_MARKS_PROBE").is_some() {
        let launch = test_marks_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEST_NOTES_PROBE").is_some() {
        let launch = test_notes_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEST_VIEW_PROBE").is_some() {
        let launch = test_view_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEST_RESULTS_PROBE").is_some() {
        let launch = test_results_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COVERAGE_VIEW_PROBE").is_some() {
        let launch = coverage_view_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_COMMENTS_VIEW_PROBE").is_some() {
        let launch = comments_view_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_TEST_COVERAGE_PROBE").is_some() {
        let file = root.join("test.js");
        let launch = coverage_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_EDITOR_OPTIONS_PROBE").is_some() {
        let launch = search_editor_options_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SNIPPET_FILES_PROBE").is_some() {
        let launch = snippet_files_probe::launch(&root);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_EDITOR_PROBE").is_some() {
        let launch = search_editor_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_DEBUG_TERMINAL_PROBE").is_some() {
        let launch = debug_terminal_probe::launch(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if std::env::var_os("CODE_GPUI_CLI_PROBE").is_some() {
        let launch = cli_probe::navigation(&root, &file);
        return open_probe(project, root, file, launch, cx);
    }
    if let Some(path) = std::env::var_os("CODE_GPUI_CLAUDE_VSIX") {
        let folder = std::env::var_os("CODE_GPUI_CLAUDE_FOLDER").map(PathBuf::from);
        claude::run(project, folder.unwrap_or(root), path.into(), cx);
        return;
    }
    let builtin = std::env::var_os("CODE_GPUI_TYPESCRIPT_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_JSON_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_CSS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_HTML_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EMMET_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_MARKDOWN_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_MARKDOWN_PREVIEW_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_MARKDOWN_EDITING_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_HTML_EMBEDDED_PROBE").is_some();
    if !builtin {
        let vsix = project.path().join("inspector.vsix");
        sample_archive(&vsix);
        let installed = crate::installed::for_workspace(&root).unwrap();
        crate::installed::stage(&vsix, &installed)
            .unwrap()
            .install()
            .unwrap();
        fs::remove_file(vsix).unwrap();
    }
    let mut launch = Launch {
        disable_extensions: false,
        project: crate::workspace::Project::single(root.clone()),
        files: vec![file.clone().into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/theme-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/language-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/custom-editors"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/notebook-extension"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/menus-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/terminal-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/secondary-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/ui-native-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/diff-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/decorations-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/completion-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/snippet-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/signature-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/javascript-snippets"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/document-symbol-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/workspace-symbol-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/formatting-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/selection-range-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/inlay-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/highlights-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/replace-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/inline-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/lens-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/semantic-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/color-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/profile-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/testing-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/notebook-renderer-fixture"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("host/test/notebook-renderer-inheritance"),
        ],
    };
    if builtin {
        launch.extensions.clear();
    }
    if std::env::var_os("CODE_GPUI_MARKDOWN_PREVIEW_PROBE").is_some() {
        markdown_preview_probe::prepare(&root);
    }
    if std::env::var_os("CODE_GPUI_MARKDOWN_EDITING_PROBE").is_some() {
        markdown_editing_probe::prepare(&root);
    }
    if std::env::var_os("CODE_GPUI_EMMET_PROBE").is_some() {
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            r#"{"emmet.triggerExpansionOnTab":true,"editor.tabSize":2,"editor.insertSpaces":true}"#,
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_TIMELINE_MENUS_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/timeline-menus-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_BLAME_PROBE").is_some() {
        source_control::Repository::timeline_fixture(&root);
        launch.extensions.clear();
    }
    if std::env::var_os("CODE_GPUI_TIMELINE_PROBE").is_some() {
        source_control::Repository::timeline_fixture(&root);
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/timeline-fixture")];
    }
    if std::env::var_os("CODE_GPUI_RECOMMENDATIONS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme")];
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/extensions.json"),
            r#"{"recommendations":["Code-GPUI.Paper-Theme","Code-GPUI.Workbench-Extension","local.review","test.skip"],"unwantedRecommendations":["TEST.skip"]}"#,
        ).unwrap();
    }
    if std::env::var_os("CODE_GPUI_PACK_PROBE").is_some() {
        launch.extensions.clear();
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_VERSIONS_PROBE").is_some() {
        launch.extensions.clear();
        modal::install(cx);
        versions_probe::registry(&root);
    }
    if std::env::var_os("CODE_GPUI_TYPESCRIPT_PROBE").is_some() {
        answers::install_all(cx);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_COMMANDS_PROBE").is_some() {
        answers::install(cx);
        extension_commands_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_REPORT_PROBE").is_some() {
        report_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_HOST_TOOLS_PROBE").is_some() {
        answers::install(cx);
        host_tools_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_CHECKS_PROBE").is_some() {
        extension_checks_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_FIND_PROBE").is_some() {
        extension_find_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_PAGE_ADDRESS_PROBE").is_some() {
        page_address_probe::launch(&root, &mut launch);
    }
    #[cfg(drawn_pages)]
    if std::env::var_os("CODE_GPUI_DRAWN_PAGES_PROBE").is_some() {
        drawn_pages_probe::launch(&root, &mut launch);
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_PAGE_KEYS_PROBE").is_some() {
        page_keys_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_PAGE_RIGHTS_PROBE").is_some() {
        page_rights_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_SEARCH_PROGRAM_PROBE").is_some() {
        search_program_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_RECOMMENDATIONS_PROBE").is_some() {
        answers::install(cx);
        extension_recommendations_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_FILTERS_PROBE").is_some() {
        answers::install(cx);
        extension_filters_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_VIEWS_PROBE").is_some() {
        answers::install(cx);
        extension_views_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_MENUS_PROBE").is_some() {
        answers::install(cx);
        extension_menus_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_UPDATES_PROBE").is_some() {
        answers::install(cx);
        extension_updates_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_SECTIONS_PROBE").is_some() {
        extension_sections_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_ALLOWED_EXTENSIONS_PROBE").is_some() {
        answers::install(cx);
        allowed_extensions_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_POLICIES_PROBE").is_some() {
        policies_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_NEEDS_PROBE").is_some() {
        answers::install(cx);
        extension_needs_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_LATE_EXTENSIONS_PROBE").is_some() {
        answers::install(cx);
        late_extensions_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_PAGE_PROBE").is_some() {
        extension_page_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_REQUESTS_PROBE").is_some() {
        answers::install(cx);
        extension_requests_probe::launch(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_BULK_UPDATES_PROBE").is_some() {
        launch.extensions.clear();
        modal::install(cx);
        bulk_probe::registry(&root);
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_PROFILES_PROBE").is_some() {
        launch.extensions.clear();
        modal::install(cx);
        extension_profiles::setup(&root);
    }
    if std::env::var_os("CODE_GPUI_OFFLINE_ROLLBACK_PROBE").is_some() {
        launch.extensions.clear();
        modal::install(cx);
        offline_rollback::setup(&root);
    }
    if std::env::var_os("CODE_GPUI_EDITOR_ACTIONS_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-actions-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_LANGUAGE_STATUS_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/language-status-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_WINDOW_STATE_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/window-state-fixture")];
    }
    if std::env::var_os("CODE_GPUI_FILE_DECORATIONS_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/file-decoration-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_QUICK_INPUT_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_LIVE_INPUT_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EXTENSION_LISTS_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/quick-input-fixture")];
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_COMPLETION_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("host/test/terminal-completions-fixture"),
        ];
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            r#"{"terminal.integrated.suggest.suggestOnTriggerCharacters":true}"#,
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_FIXES_PROBE").is_some() {
        let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
        launch.extensions = vec![
            tests.join("terminal-fixture"),
            tests.join("terminal-fixes-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_COLORS_PROBE").is_some() {
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            r#"{"workbench.colorTheme":"Default Dark Modern"}"#,
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_ENABLEMENT_PROBE").is_some() {
        let dependent = root.with_file_name("dependent");
        fs::create_dir(&dependent).unwrap();
        fs::write(dependent.join("package.json"), serde_json::to_vec(&json!({
            "publisher":"test","name":"dependent","version":"1.0.0","engines":{"vscode":"^1.90.0"},
            "extensionDependencies":["Code-GPUI.workbench-extension"]
        })).unwrap()).unwrap();
        launch.extensions = vec![
            dependent,
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme"),
        ];
    }
    if std::env::var_os("CODE_GPUI_OUTPUT_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/output-fixture")];
    }
    if std::env::var_os("CODE_GPUI_COLOR_SETTINGS_PROBE").is_some() {
        launch.disable_extensions = true;
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            serde_json::to_vec(&json!({
                "workbench.colorTheme":"Dark Modern",
                "workbench.colorCustomizations":{
                    "sideBar.background":"#221144",
                    "[Light 2026]":{"sideBar.background":"#ffede3", "terminal.ansiGreen":"#275831"}
                }
            }))
            .unwrap(),
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_WEBVIEW_RESTORE_PROBE").is_some() {
        launch.files.clear();
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/serializer-fixture")];
    }
    if std::env::var_os("CODE_GPUI_CUSTOM_BACKUP_PROBE").is_some() {
        launch.files.clear();
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/custom-editors")];
    }
    if std::env::var_os("CODE_GPUI_CUSTOM_NAVIGATION_PROBE").is_some() {
        launch.files.clear();
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/custom-navigation-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_DEBUG_HOVER_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_INLINE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_VISUALIZER_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_PARALLEL_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_CONSOLES_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug")];
        if std::env::var_os("CODE_GPUI_DEBUG_VISUALIZER_PROBE").is_some() {
            launch
                .extensions
                .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-visualizer"));
        }
    }
    if std::env::var_os("CODE_GPUI_THREADS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_FRAME_CONTROL_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_REVERSE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_CURSOR_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/thread-debug")];
    }
    if std::env::var_os("CODE_GPUI_DEBUG_SOURCE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_PRESENTATION_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_LOADED_SOURCES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EXCEPTION_FILTERS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EXCEPTION_INFO_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/inline-debug")];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CREATE_PROBE").is_some() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        launch.extensions = vec![
            base.join("examples/notebook-extension"),
            base.join("host/test/notebook-create-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_KERNEL_PROBE").is_some() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        launch.extensions = vec![
            base.join("examples/notebook-extension"),
            base.join("host/test/notebook-kernel-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_STATUS_PROBE").is_some() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        launch.extensions = vec![
            base.join("examples/notebook-extension"),
            base.join("host/test/notebook-status-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CELLS_PROBE").is_some() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        launch.extensions = vec![
            base.join("examples/notebook-extension"),
            base.join("host/test/notebook-cell-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_TOOLBAR_PROBE").is_some() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        launch.extensions = vec![
            base.join("examples/notebook-extension"),
            base.join("host/test/notebook-toolbar-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_EDITS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_NOTEBOOK_COLUMNS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_NOTEBOOK_SELECTIONS_PROBE").is_some()
    {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        launch.extensions = vec![
            base.join("examples/notebook-extension"),
            base.join("host/test/notebook-edit-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_AS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/notebook-extension")];
    }
    if std::env::var_os("CODE_GPUI_TASK_INPUTS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/input-fixture")];
    }
    if std::env::var_os("CODE_GPUI_ENCODING_TOOLS_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/encoding-tools-fixture"),
        ];
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            r#"{
            "[plaintext]": { "files.encoding": "windows1252" },
            "[javascript]": { "files.encoding": "shiftjis" }
        }"#,
        )
        .unwrap();
        fs::write(&file, "active\n").unwrap();
        fs::write(root.join("money.txt"), b"\x80 caf\xe9\r\n").unwrap();
        fs::write(root.join("japan.js"), b"\x93\x8c\x8b\x9e x\r\n").unwrap();
    }
    if std::env::var_os("CODE_GPUI_ENCODING_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-eol-fixture")];
        fs::write(&file, "café\r\n").unwrap();
    }
    if std::env::var_os("CODE_GPUI_EOL_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-eol-fixture")];
        fs::write(&file, "first 😀\nnext\n").unwrap();
    }
    if std::env::var_os("CODE_GPUI_LINKS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/links-fixture")];
    }
    if std::env::var_os("CODE_GPUI_TREE_SELECTION_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/tree-selection-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_TREE_MENUS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/tree-menu-fixture")];
    }
    if std::env::var_os("CODE_GPUI_TREE_DRAG_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/tree-drag-fixture")];
    }
    if std::env::var_os("CODE_GPUI_VIRTUAL_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/virtual-fixture")];
    }
    if std::env::var_os("CODE_GPUI_RESOURCE_LABEL_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/resource-label-fixture"),
        ];
    }
    if let Some(seti) = std::env::var_os("CODE_GPUI_SETI_PROBE") {
        launch.extensions = vec![seti.into()];
        for file in [
            "app.js",
            "example.rs",
            "hello.py",
            "README.md",
            "index.html",
            "data.json",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
    }
    if std::env::var_os("CODE_GPUI_FILE_EVENTS_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_RESOURCE_EDIT_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/resource-fixture")];
    }
    if std::env::var_os("CODE_GPUI_RENAME_SUGGESTIONS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/rename-names-fixture")];
    }
    if std::env::var_os("CODE_GPUI_PASTE_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/paste-fixture")];
    }
    if std::env::var_os("CODE_GPUI_FILE_DROP_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/drop-fixture")];
        fs::write(root.join("target.js"), "😀x").unwrap();
    }
    if std::env::var_os("CODE_GPUI_BROWSER_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/browser-tabs-fixture")];
    }
    if std::env::var_os("CODE_GPUI_INSET_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/inset-fixture")];
        fs::write(&file, "one\ntwo\nthree\n".repeat(60)).unwrap();
    }
    if std::env::var_os("CODE_GPUI_WORKSPACE_SNIPPET_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SNIPPET_PLACEHOLDER_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/snippet-fixture")];
    }
    if std::env::var_os("CODE_GPUI_BRACKETS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/comments-fixture")];
        fs::write(&file, "a(😀)\r\nb[cd]").unwrap();
        fs::write(root.join("sample.demo-comments"), "{{β😀}}").unwrap();
    }
    if std::env::var_os("CODE_GPUI_COMMENTS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/comments-fixture")];
        fs::write(&file, "ab 😀\r\ncd").unwrap();
        fs::write(root.join("sample.demo-comments"), "    hello").unwrap();
    }
    if std::env::var_os("CODE_GPUI_EDIT_SEQUENCE_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/edit-sequence-fixture")];
        launch.files = vec![root.join("sequence.txt").into()];
        fs::write(launch.files[0].path(), "").unwrap();
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(root.join(".vscode/settings.json"), r#"{"files.eol":"\n"}"#).unwrap();
    }
    if std::env::var_os("CODE_GPUI_UNTITLED_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_EXTENSION_RUNTIME_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/untitled-fixture")];
    }
    if std::env::var_os("CODE_GPUI_SYNTAX_TOKENS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/syntax-tokens-fixture")];
        launch.files = vec![root.join("syntax.js").into()];
        fs::write(
            launch.files[0].path(),
            "const face = \"😀\";\n// note\nconst ok = /face+/gi;\n",
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_LOCALIZATION_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/localization-fixture")];
    }
    if std::env::var_os("CODE_GPUI_REVIEW_COMMENTS_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/review-comments-fixture"),
        ];
        fs::write(&file, "first\nreview 😀\nnext 🌎\nlast\noutside\n").unwrap();
    }
    if std::env::var_os("CODE_GPUI_MULTI_HIGHLIGHT_PROBE").is_some() {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/multi-highlight-fixture"),
        ];
        launch.files = vec![root.join("multi-main.js").into()];
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            r#"{"editor.occurrencesHighlight":"multiFile"}"#,
        )
        .unwrap();
        fs::write(launch.files[0].path(), "let count = 1;\ncount++;\n").unwrap();
        fs::write(root.join("multi-peer.js"), "/*🐈*/ count += count;\n").unwrap();
        fs::write(root.join("unrelated.js"), "count();\n").unwrap();
    }
    let editing = std::env::var_os("CODE_GPUI_EDITOR_COMMANDS_PROBE").is_some();
    if editing
        || std::env::var_os("CODE_GPUI_MULTI_CURSOR_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_LINE_COMMANDS_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/multi-cursor-fixture")];
        let text = editing.then(editor_commands_probe::text);
        fs::write(&file, text.unwrap_or_else(|| "red 😀\nred".into())).unwrap();
    }
    if std::env::var_os("CODE_GPUI_AUTO_INDENT_PROBE").is_some() {
        auto_indent_probe::prepare(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_TYPING_PROBE").is_some() {
        typing_probe::prepare(&root, &mut launch);
    }
    if std::env::var_os("CODE_GPUI_SAVING_PROBE").is_some() {
        saving_probe::prepare(&root, &mut launch);
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_FRAME_PROBE").is_some() {
        frame_probe::prepare(&root);
    }
    if std::env::var_os("CODE_GPUI_APP_ZOOM_PROBE").is_some() {
        app_zoom_probe::prepare(&root);
    }
    if std::env::var_os("CODE_GPUI_PLACES_PROBE").is_some() {
        places_probe::prepare(&root);
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_TABS_PROBE").is_some() {
        tabs_probe::prepare(&root);
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_FOLDING_PROBE").is_some() {
        launch
            .extensions
            .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/hierarchy-fixture"));
    }
    if std::env::var_os("CODE_GPUI_SCM_GUTTER_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/scm-diff-fixture")];
    }
    if std::env::var_os("CODE_GPUI_SCM_HISTORY_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/scm-history-fixture")];
    }
    if std::env::var_os("CODE_GPUI_SCM_DIFF_PROBE").is_some() {
        launch
            .extensions
            .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/scm-diff-fixture"));
    }
    if std::env::var_os("CODE_GPUI_SCM_PROBE").is_some() {
        launch
            .extensions
            .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/scm-fixture"));
    }
    if std::env::var_os("CODE_GPUI_MANAGED_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/managed-fixture")];
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_RELATED_SEARCH_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/related-fixture")];
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_MCP_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/mcp-fixture")];
        modal::install(cx);
    }
    let enterprise = std::env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some();
    if enterprise {
        let state = root.with_file_name("enterprise-smoke-state");
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join("settings.json"),
            r#"{"mcp.enterpriseManagedAuth.idp":{"issuer":"https://login.invalid","clientId":"organization"}}"#).unwrap();
    }
    if enterprise || std::env::var_os("CODE_GPUI_DEVICE_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/device-fixture")];
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_SPEECH_PROBE").is_some() {
        fs::write(root.join("speech.txt"), "source").unwrap();
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/speech-fixture")];
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_SEMANTIC_SEARCH_PROBE").is_some() {
        fs::write(root.join("test.js"), "source").unwrap();
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/semantic-search-fixture"),
        ];
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_GIT_PROBE").is_some() {
        source_control::Repository::timeline_fixture(&root);
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/git-fixture")];
    }
    let identity_probe = std::env::var_os("CODE_GPUI_IDENTITY_PROBE").is_some();
    if std::env::var_os("CODE_GPUI_PORTS_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/ports-fixture")];
    }
    if std::env::var_os("CODE_GPUI_POWER_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/power-fixture")];
    }
    if identity_probe || std::env::var_os("CODE_GPUI_ROOTS_PROBE").is_some() {
        let second = root.with_file_name("second");
        fs::create_dir(&second).unwrap();
        fs::create_dir(second.join(".vscode")).unwrap();
        fs::write(
            second.join(".vscode/settings.json"),
            r#"{"editor.tabSize":7}"#,
        )
        .unwrap();
        let other = second.join("notes.txt");
        fs::write(&other, "from second").unwrap();
        let saved = root.with_file_name("Demo.code-workspace");
        fs::write(&saved, r#"{"folders":[{"path":"hello-world","name":"API"},{"path":"second","name":"Web"}],"settings":{"editor.tabSize":3}}"#).unwrap();
        launch.project = workspace::Project::open(vec![saved]).unwrap();
        launch.files.push(other.into());
        launch.extensions.truncate(1);
        launch
            .extensions
            .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/quick-input-fixture"));
        if identity_probe {
            launch.extensions =
                vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/identity-fixture")];
            modal::install(cx);
        }
    }
    if std::env::var_os("CODE_GPUI_LIVE_ROOTS_PROBE").is_some() {
        let extra = root.join("extra");
        fs::create_dir_all(extra.join(".vscode")).unwrap();
        fs::write(
            extra.join(".vscode/settings.json"),
            r#"{"editor.tabSize":7}"#,
        )
        .unwrap();
        let saved = root.with_file_name("Live.code-workspace");
        fs::write(&saved, "{\n  // preserved\n  \"folders\": [{\"path\":\"hello-world\",\"name\":\"Original\"}],\n  \"settings\":{\"editor.tabSize\":3}\n}").unwrap();
        launch.project = workspace::Project::open(vec![saved]).unwrap();
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/live-roots-fixture")];
    }
    if std::env::var_os("CODE_GPUI_PROFILE_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/profiles-fixture")];
        // Never seed shortcuts in the default profile of the person running this.
        assert!(std::env::var_os("CODE_GPUI_DATA_DIR").is_some());
        let profile = settings::profile().unwrap();
        fs::create_dir_all(&profile).unwrap();
        fs::File::create_new(profile.join("keybindings.json"))
            .unwrap()
            .write_all(
                br#"[
    // Kept through an import
    { "key": "ctrl+k ctrl+g", "command": "workbench.action.toggleSidebarVisibility" },
    { "key": "ctrl+k ctrl+q", "command": "demo.send", "args": { "text": "private" } }
]"#,
            )
            .unwrap();
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_MODAL_PROBE").is_some() {
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
        launch.extensions = vec![
            fixtures.join("ui-native-fixture"),
            fixtures.join("guarded-model-fixture"),
        ];
        modal::install(cx);
    }
    if std::env::var_os("CODE_GPUI_INDENT_GUIDES_PROBE").is_some() {
        fs::write(
            &file,
            format!(
                "root\n  child\n    nested\n\n\tpeer\n  sibling\nend\n    {}\n",
                "wrap ".repeat(76)
            ),
        )
        .unwrap();
        launch.extensions.clear();
    }
    if std::env::var_os("CODE_GPUI_SPLIT_EDITOR_PROBE").is_some() {
        fs::write(
            &file,
            format!("alpha 😀 beta\n{}", "scroll target\n".repeat(110)),
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_VISIBLE_RANGES_PROBE").is_some() {
        let mut rows = vec!["view 😀"; 150];
        rows[1..5].fill("  nested");
        fs::write(&file, rows.join("\n")).unwrap();
    }
    if std::env::var_os("CODE_GPUI_SELECTION_SOURCE_PROBE").is_some() {
        fs::write(&file, "alpha 😀 beta\nsecond line\nthird").unwrap();
    }
    if std::env::var_os("CODE_GPUI_CURSOR_MOTION_PROBE").is_some() {
        let mut lines = vec!["  row text"; 101];
        lines[..11].copy_from_slice(&[
            "Ae\u{301}😀Z",
            "  abcdefgh  ",
            "x",
            "0123456789abcdef",
            "",
            "  ",
            "fold",
            "  child",
            "  child",
            "after",
            "",
        ]);
        lines[20..23].copy_from_slice(&[
            "foo.bar ++ baz",
            "foo.bar ++ baz",
            "HTTPServer2Id snake_case",
        ]);
        lines[100] = "end";
        fs::write(&file, lines.join("\n")).unwrap();
    }
    if std::env::var_os("CODE_GPUI_CURSOR_MOTION_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SELECTION_SOURCE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DIFF_DOCUMENT_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DIFF_VIEWPORT_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_COPY_EDITOR_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_VISIBLE_RANGES_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SPLIT_EDITOR_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_RECENT_CLOSE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_TAB_MOVE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_GROUP_NAV_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_LAYOUT_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SIZING_PROBE").is_some()
    {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-layout-fixture")];
    }
    if std::env::var_os("CODE_GPUI_CENTERED_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_SIZING_PROBE").is_some()
    {
        // We measure sash motion through the text input edges. As in the
        // panel probe, keep the minimap visible but below its 23% cap even
        // in a minimum-width group so it doesn't resize during the gesture.
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            json!({"editor.minimap.maxColumn":24}).to_string(),
        )
        .unwrap();
    }
    if std::env::var_os("CODE_GPUI_CENTERED_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_ZEN_PROBE").is_some()
    {
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-options-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_GUIDES_PROBE").is_some() {
        fs::write(
            &file,
            format!(
                "  let a  = foo\t   \n\tlet next = 🔵  text\n\n{}\n",
                "a b  c ".repeat(80)
            ),
        )
        .unwrap();
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-options-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_TYPOGRAPHY_PROBE").is_some() {
        fs::write(
            &file,
            (1..=24)
                .map(|n| format!("Example line {n:02}"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        launch.extensions = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/editor-options-fixture"),
        ];
    }
    if std::env::var_os("CODE_GPUI_SECONDARY_PROBE").is_some() {
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/secondary-fixture")];
    }
    if std::env::var_os("CODE_GPUI_PANEL_ICON_PROBE").is_some() {
        // Keep another root in the session to check ownership of packaged art.
        launch.extensions =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme")];
    }
    open_probe(project, root, file, launch, cx);
}

/// The middle of the screen, or beside it if the pointer of the computer is
/// there. A window below the pointer hears of it whenever another window goes
/// away, and that would look like a move of the workflow.
fn beside_pointer(cx: &App) -> Bounds<gpui::Pixels> {
    let middle = Bounds::centered(None, size(px(1180.), px(760.)), cx);
    #[cfg(windows)]
    {
        use ::windows::Win32::{
            Foundation::POINT,
            UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_CXSCREEN},
        };
        let Some(screen) = cx.primary_display().map(|display| display.bounds()) else {
            return middle;
        };
        let mut at = POINT::default();
        // SAFETY: Both only write to or return plain numbers.
        let (known, width) = unsafe { (GetCursorPos(&mut at), GetSystemMetrics(SM_CXSCREEN)) };
        let scale = width as f32 / f32::from(screen.size.width);
        let pointer = gpui::point(px(at.x as f32 / scale), px(at.y as f32 / scale));
        let room = px(40.);
        if known.is_ok() && middle.dilate(room).contains(&pointer) {
            let mut beside = middle;
            beside.origin.x = match pointer.x < screen.center().x {
                true => pointer.x + room,
                false => pointer.x - room - middle.size.width,
            };
            return beside;
        }
    }
    middle
}

fn open_probe(
    project: tempfile::TempDir,
    root: PathBuf,
    file: PathBuf,
    launch: Launch,
    cx: &mut App,
) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(beside_pointer(cx))),
        // Windows needs a visible HWND for its swap chain to acquire the
        // requested size. WebKit also needs a real frame for viewport checks.
        show: cfg!(windows)
            || std::env::var_os("CODE_GPUI_BROWSER_PROBE").is_some()
            || std::env::var_os("CODE_GPUI_SPLIT_PROBE").is_some()
            || std::env::var_os("CODE_GPUI_INSET_PROBE").is_some(),
        focus: false,
        ..Default::default()
    };
    let history = project.path().join("history");
    let opened = gpui_kit::open_window(options, cx, move |w, cx| {
        if std::env::var_os("CODE_GPUI_CLI_PROBE").is_none()
            && std::env::var_os("CODE_GPUI_ROUTING_PROBE").is_none()
        {
            super::session::exercise_restore(w, cx);
            super::trust::exercise(w, cx);
            super::source_control::exercise_selection(w, cx);
        }
        cx.set_global(recent::SmokeProfile(history));
        system_drag::watch(w, cx);
        cx.new(|cx| {
            let mut app = Workbench::new(launch, w, cx);
            // Only one workflow expects a bar that opens by itself.
            if std::env::var_os("CODE_GPUI_WINDOW_PARTS_PROBE").is_none() {
                app.secondary.first = None;
            }
            app
        })
    });
    cx.spawn(async move |cx| {
        let (handle, view) = opened.await?;
        // An assertion must not unwind across the Windows event callback.
        // Leave the loop normally to release the host and browser profiles,
        // then report failure to the calling shell.
        let run = exercise(handle, view.clone(), root, file, cx);
        if std::panic::AssertUnwindSafe(run)
            .catch_unwind()
            .await
            .is_err()
        {
            FAILED.store(true, Ordering::Relaxed);
        }
        view.read_with(cx, |app, _| app.finish_session(true))?;
        // NSApplication.terminate exits successfully without returning to
        // main. Preserve the failing assertion's exit code for macOS runners.
        #[cfg(target_os = "macos")]
        if FAILED.load(Ordering::Relaxed) {
            view.update(cx, |app, _| drop(app.host.take()));
            drop(project);
            std::process::exit(1);
        }
        cx.update(|cx| {
            windows::end(cx);
            // Work that follows must not get in its way.
            cx.spawn(async |_| std::thread::sleep(Duration::from_millis(20)))
                .detach();
        });
        drop(project);
        Ok::<_, anyhow::Error>(())
    })
    .detach_and_log_err(cx);
}

macro_rules! wait_until {
    ($view:expr, $cx:expr, $condition:expr) => {{
        // A busy computer needs its time.
        for _ in 0..375 {
            if $view.read_with($cx, $condition) {
                break;
            }
            $cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        $view.read_with($cx, |app, cx| {
            assert!(
                ($condition)(app, cx),
                "{}: {:?}\n{}",
                stringify!($condition),
                app.output,
                app.open_where()
            )
        });
    }};
}

#[path = "smoke/accessible_view.rs"]
mod accessible_view_probe;
#[path = "smoke/accounts.rs"]
mod accounts_probe;
#[path = "smoke/action_list.rs"]
mod action_list_probe;
#[path = "smoke/after_suggestion.rs"]
mod after_suggestion_probe;
#[path = "smoke/allowed_extensions.rs"]
mod allowed_extensions_probe;
#[path = "smoke/api_tests.rs"]
mod api_tests;
#[path = "smoke/app_zoom.rs"]
mod app_zoom_probe;
#[path = "smoke/arrange.rs"]
mod arrange_probe;
#[path = "smoke/auto_indent.rs"]
mod auto_indent_probe;
#[path = "smoke/folder_tasks.rs"]
mod automatic_tasks_probe;
#[path = "smoke/beside_list.rs"]
mod beside_list_probe;
#[path = "smoke/brackets.rs"]
mod brackets_probe;
#[path = "smoke/breakpoints.rs"]
mod breakpoints_probe;
#[cfg(not(target_os = "macos"))]
#[path = "smoke/browser_device.rs"]
mod browser_device_probe;
#[path = "smoke/browsers.rs"]
mod browser_probe;
#[cfg(not(target_os = "macos"))]
#[path = "smoke/browser_restart.rs"]
mod browser_restart_probe;
#[cfg(not(target_os = "macos"))]
#[path = "smoke/browser_site.rs"]
mod browser_site_probe;
#[cfg(not(target_os = "macos"))]
#[path = "smoke/browser_tab.rs"]
mod browser_tab_probe;
#[path = "smoke/builtin_views.rs"]
mod builtin_views_probe;
#[path = "smoke/bulk.rs"]
mod bulk_probe;
#[path = "smoke/cards.rs"]
mod cards_probe;
#[path = "smoke/carousel.rs"]
mod carousel_probe;
#[path = "smoke/color_samples.rs"]
mod color_samples;
#[path = "smoke/diagrams.rs"]
mod diagrams_probe;
#[path = "smoke/formulas.rs"]
mod formulas_probe;
#[path = "smoke/no_keyring.rs"]
mod no_keyring_probe;
#[path = "smoke/proxy_auth.rs"]
mod proxy_auth_probe;
#[path = "smoke/system_proxy.rs"]
mod system_proxy_probe;

#[path = "smoke/cell_links.rs"]
mod cell_links_probe;
#[path = "smoke/cell_texts.rs"]
mod cell_texts_probe;
#[path = "smoke/changes_view.rs"]
mod changes_view_probe;
#[path = "smoke/cli.rs"]
mod cli_probe;
#[path = "smoke/color_themes.rs"]
mod color_themes_probe;
#[path = "smoke/colored_copy.rs"]
mod colored_copy_probe;
#[path = "smoke/colors.rs"]
mod colors_probe;
#[path = "smoke/comments_view.rs"]
mod comments_view_probe;
#[path = "smoke/compared_reading.rs"]
mod compared_reading_probe;
#[path = "smoke/compared_sides.rs"]
mod compared_sides_probe;
#[path = "smoke/comparison_editing.rs"]
mod comparison_editing_probe;
#[path = "smoke/comparison_hiding.rs"]
mod comparison_hiding_probe;
#[path = "smoke/comparison_original.rs"]
mod comparison_original_probe;
#[path = "smoke/comparison_scopes.rs"]
mod comparison_scopes_probe;
#[path = "smoke/comparison_texts.rs"]
mod comparison_texts_probe;
#[path = "smoke/comparisons.rs"]
mod comparisons_probe;
#[path = "smoke/composing.rs"]
mod composing_probe;
#[path = "smoke/configuration_files.rs"]
mod configuration_files_probe;
#[path = "smoke/task_config.rs"]
mod configure_task_probe;
#[path = "smoke/conflict_actions.rs"]
mod conflict_actions_probe;
#[path = "smoke/conform.rs"]
mod conform_probe;
#[path = "smoke/control_letters.rs"]
mod control_letters_probe;
#[path = "smoke/copying.rs"]
mod copying_probe;
#[path = "smoke/coverage.rs"]
mod coverage_probe;
#[path = "smoke/coverage_view.rs"]
mod coverage_view_probe;
#[path = "smoke/crumbs.rs"]
mod crumbs_probe;
#[path = "smoke/custom_navigation.rs"]
mod custom_navigation_probe;
#[path = "smoke/custom_restore.rs"]
mod custom_restore_probe;
#[path = "smoke/debug_lines.rs"]
mod debug_lines_probe;
#[path = "smoke/debug_parts.rs"]
mod debug_parts_probe;
#[path = "smoke/debug_session.rs"]
mod debug_session_probe;
#[path = "smoke/debug_terminal.rs"]
mod debug_terminal_probe;
#[path = "smoke/debug_values.rs"]
mod debug_values_probe;
#[path = "smoke/decoration_hovers.rs"]
mod decoration_hovers_probe;
#[path = "smoke/decoration_looks.rs"]
mod decoration_looks_probe;
#[path = "smoke/decoration_places.rs"]
mod decoration_places_probe;
#[path = "smoke/developer.rs"]
mod developer_probe;
#[path = "smoke/diff_moves.rs"]
mod diff_moves_probe;
#[path = "smoke/diff_selection.rs"]
mod diff_selection_probe;
#[path = "smoke/diff_split.rs"]
mod diff_split_probe;
#[path = "smoke/diff_viewer.rs"]
mod diff_viewer_probe;
#[path = "smoke/diff_words.rs"]
mod diff_words_probe;
#[path = "smoke/disassembly.rs"]
mod disassembly_probe;
#[path = "smoke/display_language.rs"]
mod display_language_probe;
#[path = "smoke/drag_containers.rs"]
mod drag_containers_probe;
#[path = "smoke/dragging.rs"]
mod dragging_probe;
#[cfg(drawn_pages)]
#[path = "smoke/drawn_pages.rs"]
mod drawn_pages_probe;
#[cfg(drawn_pages)]
#[path = "smoke/drawn_tabs.rs"]
mod drawn_tabs_probe;
#[path = "smoke/edit_sequence.rs"]
mod edit_sequence_probe;
#[path = "smoke/editor_commands.rs"]
mod editor_commands_probe;
#[path = "smoke/editor_menus.rs"]
mod editor_menus_probe;
#[path = "smoke/editor_navigation.rs"]
mod editor_navigation;
#[path = "smoke/editor_windows.rs"]
mod editor_windows_probe;
#[path = "smoke/excludes.rs"]
mod excludes_probe;
#[path = "smoke/explorer_files.rs"]
mod explorer_files;
#[path = "smoke/explorer_selection.rs"]
mod explorer_selection;
#[path = "smoke/explorer_undo.rs"]
mod explorer_undo;
#[path = "smoke/explorer_views.rs"]
mod explorer_views;
#[path = "smoke/extension_checks.rs"]
mod extension_checks_probe;
#[path = "smoke/extension_commands.rs"]
mod extension_commands_probe;
#[path = "smoke/extension_editing.rs"]
mod extension_editing_probe;
#[path = "smoke/extension_editors.rs"]
mod extension_editors_probe;
#[path = "smoke/extension_filters.rs"]
mod extension_filters_probe;
#[path = "smoke/extension_find.rs"]
mod extension_find_probe;
#[path = "smoke/extension_lists.rs"]
mod extension_lists_probe;
#[path = "smoke/extension_menus.rs"]
mod extension_menus_probe;
#[path = "smoke/extension_needs.rs"]
mod extension_needs_probe;
#[path = "smoke/extension_page.rs"]
mod extension_page_probe;
#[path = "smoke/extension_pages.rs"]
mod extension_pages_probe;
#[path = "smoke/extension_profiles.rs"]
mod extension_profiles;
#[path = "smoke/extension_recommendations.rs"]
mod extension_recommendations_probe;
#[path = "smoke/extension_requests.rs"]
mod extension_requests_probe;
#[path = "smoke/extension_sections.rs"]
mod extension_sections_probe;
#[path = "smoke/extension_shells.rs"]
mod extension_shells_probe;
#[path = "smoke/extension_trees.rs"]
mod extension_trees_probe;
#[path = "smoke/extension_updates.rs"]
mod extension_updates_probe;
#[path = "smoke/extension_views.rs"]
mod extension_views_probe;
#[path = "smoke/faces.rs"]
mod faces;
#[path = "smoke/far_tabs.rs"]
mod far_tabs_probe;
#[path = "smoke/file_dialogs.rs"]
mod file_dialogs_probe;
#[path = "smoke/file_edits.rs"]
mod file_edits;
#[path = "smoke/file_list.rs"]
mod file_list_probe;
#[path = "smoke/file_marks.rs"]
mod file_marks_probe;
#[path = "smoke/find.rs"]
mod find_probe;
#[path = "smoke/fonts.rs"]
mod fonts_probe;
#[path = "smoke/frame.rs"]
mod frame_probe;
#[path = "smoke/git_actions.rs"]
mod git_actions_probe;
#[path = "smoke/git_api.rs"]
mod git_api_probe;
#[path = "smoke/git_artifacts.rs"]
mod git_artifacts_probe;
#[path = "smoke/git_asking.rs"]
mod git_asking_probe;
#[path = "smoke/git_cards.rs"]
mod git_cards_probe;
#[path = "smoke/git_commits.rs"]
mod git_commits_probe;
#[path = "smoke/git_compare.rs"]
mod git_compare_probe;
#[path = "smoke/git_details.rs"]
mod git_details_probe;
#[path = "smoke/git_finding.rs"]
mod git_finding_probe;
#[cfg(feature = "smoke")]
#[path = "smoke/git_lists.rs"]
mod git_lists_probe;
#[path = "smoke/git_merge.rs"]
mod git_merge_probe;
#[path = "smoke/git_partial.rs"]
mod git_partial_probe;
#[path = "smoke/git_start.rs"]
mod git_start_probe;
#[path = "smoke/git_sync.rs"]
mod git_sync_probe;
#[path = "smoke/git_together.rs"]
mod git_together_probe;
#[path = "smoke/guides.rs"]
mod guides_probe;
#[path = "smoke/hidden_buttons.rs"]
mod hidden_buttons_probe;
#[path = "smoke/hint_parts.rs"]
mod hint_parts_probe;
#[path = "smoke/history.rs"]
mod history_probe;
#[path = "smoke/host_tools.rs"]
mod host_tools_probe;
#[path = "smoke/hovers.rs"]
mod hovers_probe;
#[path = "smoke/image_diffs.rs"]
mod image_diffs_probe;
#[path = "smoke/images.rs"]
mod images_probe;
#[path = "smoke/insets.rs"]
mod inset_probe;
#[path = "smoke/jupyter.rs"]
mod jupyter_probe;
#[path = "smoke/key_menus.rs"]
mod key_menus_probe;
#[path = "smoke/languages.rs"]
mod languages_probe;
#[path = "smoke/large_files.rs"]
mod large_files_probe;
#[path = "smoke/late_extensions.rs"]
mod late_extensions_probe;
#[path = "smoke/launcher.rs"]
mod launcher_probe;
#[path = "smoke/layout.rs"]
mod layout_probe;
#[path = "smoke/line_ends.rs"]
mod line_ends_probe;
#[path = "smoke/line_reading.rs"]
mod line_reading_probe;
#[path = "smoke/lines.rs"]
mod lines_probe;
#[path = "smoke/linked_editing.rs"]
mod linked_editing_probe;
#[path = "smoke/list_bars.rs"]
mod list_bars_probe;
#[path = "smoke/list_editing.rs"]
mod list_editing_probe;
#[path = "smoke/list_marks.rs"]
mod list_marks_probe;
#[path = "smoke/lists.rs"]
mod lists_probe;
#[path = "smoke/local_history.rs"]
mod local_history_probe;
#[path = "smoke/lookalikes.rs"]
mod lookalikes_probe;
#[path = "smoke/machine.rs"]
mod machine_probe;
#[path = "smoke/map_headers.rs"]
mod map_headers_probe;
#[path = "smoke/markdown_editing.rs"]
mod markdown_editing_probe;
#[path = "smoke/markdown_preview.rs"]
mod markdown_preview_probe;
#[path = "smoke/menu_key.rs"]
mod menu_key_probe;
#[path = "smoke/menu_table.rs"]
mod menu_table_probe;
#[path = "smoke/merge_editor.rs"]
mod merge_editor_probe;
#[path = "smoke/merge_marks.rs"]
mod merge_marks_probe;
#[path = "smoke/merge_sides.rs"]
mod merge_sides_probe;
#[path = "smoke/more_editors.rs"]
mod more_editors_probe;
#[path = "smoke/moved_pages.rs"]
mod moved_pages_probe;
#[path = "smoke/old_settings.rs"]
mod old_settings_probe;
#[path = "smoke/own_folds.rs"]
mod own_folds_probe;
#[path = "smoke/placed_cursors.rs"]
mod placed_cursors_probe;
#[path = "smoke/pointing.rs"]
mod pointing_probe;
#[path = "smoke/policies.rs"]
mod policies_probe;
#[path = "smoke/proposals.rs"]
mod proposals_probe;
#[path = "smoke/search_kept.rs"]
mod search_kept_probe;
#[path = "smoke/search_text_large.rs"]
mod search_text_large_probe;
#[path = "smoke/search_text.rs"]
mod search_text_probe;
#[path = "smoke/side_comments.rs"]
mod side_comments_probe;
#[path = "smoke/sites.rs"]
mod sites_probe;
#[path = "smoke/toolbars.rs"]
mod toolbars_probe;
#[path = "smoke/tree_finding.rs"]
mod tree_finding_probe;
#[path = "smoke/wrap_column.rs"]
mod wrap_column_probe;
pub(super) use every_menu_probe::marked;
pub(super) use menu_key_probe::{keep_items, keeps as keeps_menu, opened as opened_menus};
#[path = "smoke/auto_saves.rs"]
mod auto_saves_probe;
#[path = "smoke/chosen_tabs.rs"]
mod chosen_tabs_probe;
#[path = "smoke/closed_cells.rs"]
mod closed_cells;
#[path = "smoke/condition_names.rs"]
mod condition_names_probe;
#[path = "smoke/conditions.rs"]
mod conditions_probe;
#[path = "smoke/debug_menus.rs"]
mod debug_menus_probe;
#[path = "smoke/default_keys.rs"]
mod default_keys_probe;
#[path = "smoke/detection.rs"]
mod detection_probe;
#[path = "smoke/docs_pictures.rs"]
mod docs_pictures_probe;
#[path = "smoke/edge_corners.rs"]
mod edge_corners_probe;
#[path = "smoke/editor_kind.rs"]
mod editor_kind_probe;
#[path = "smoke/every_menu.rs"]
mod every_menu_probe;
#[path = "smoke/every_window.rs"]
mod every_window_probe;
#[path = "smoke/extension_debug.rs"]
mod extension_debug_probe;
#[path = "smoke/halves.rs"]
mod halves_probe;
#[path = "smoke/inline_edits.rs"]
mod inline_edits_probe;
#[path = "smoke/inner_views.rs"]
mod inner_views_probe;
#[path = "smoke/interactive.rs"]
mod interactive_probe;
#[path = "smoke/js_debug.rs"]
mod js_debug_probe;
#[path = "smoke/js_profile.rs"]
mod js_profile_probe;
#[path = "smoke/json_schemas.rs"]
mod json_schemas;
#[path = "smoke/key_arguments.rs"]
mod key_arguments_probe;
#[path = "smoke/key_commands.rs"]
mod key_commands_probe;
#[path = "smoke/key_places.rs"]
mod key_places_probe;
#[path = "smoke/leftovers.rs"]
mod leftovers_probe;
#[path = "smoke/menu_places.rs"]
mod menu_places_probe;
#[path = "smoke/minimap.rs"]
mod minimap_probe;
#[path = "smoke/modal_editor.rs"]
mod modal_editor_probe;
#[path = "smoke/move_containers.rs"]
mod move_containers_probe;
#[path = "smoke/moved_history.rs"]
mod moved_history;
#[path = "smoke/multi_diff.rs"]
mod multi_diff_probe;
#[path = "smoke/multi_highlight.rs"]
mod multi_highlight_probe;
#[path = "smoke/notebook_cases.rs"]
mod notebook_cases_probe;
#[path = "smoke/notebook_cells.rs"]
mod notebook_cells_probe;
#[path = "smoke/notebook_colors.rs"]
mod notebook_colors_probe;
#[path = "smoke/notebook_compare.rs"]
mod notebook_compare_probe;
#[path = "smoke/notebook_cursors.rs"]
mod notebook_cursors_probe;
#[path = "smoke/notebook_debug.rs"]
mod notebook_debug_probe;
#[path = "smoke/notebook_editors.rs"]
mod notebook_editors_probe;
#[path = "smoke/notebook_files.rs"]
mod notebook_files_probe;
#[path = "smoke/notebook_find.rs"]
mod notebook_find_probe;
#[path = "smoke/notebook_folds.rs"]
mod notebook_folds_probe;
#[path = "smoke/notebook_follows.rs"]
mod notebook_follows_probe;
#[path = "smoke/notebook_format.rs"]
mod notebook_format_probe;
#[path = "smoke/notebook_layout.rs"]
mod notebook_layout_probe;
#[path = "smoke/notebook_long.rs"]
mod notebook_long_probe;
#[path = "smoke/notebook_look.rs"]
mod notebook_look_probe;
#[path = "smoke/notebook_moves.rs"]
mod notebook_moves;
#[cfg(feature = "smoke")]
#[path = "smoke/notebook_outline.rs"]
mod notebook_outline_probe;
#[path = "smoke/notebook_outputs.rs"]
mod notebook_outputs_probe;
#[path = "smoke/notebook_paste.rs"]
mod notebook_paste_probe;
#[path = "smoke/notebook_paths.rs"]
mod notebook_paths_probe;
#[path = "smoke/notebook_peek.rs"]
mod notebook_peek_probe;
#[path = "smoke/notebook_tall.rs"]
mod notebook_tall_probe;
#[path = "smoke/notebook_typing.rs"]
mod notebook_typing_probe;
#[path = "smoke/notebook_undo.rs"]
mod notebook_undo_probe;
#[cfg(feature = "smoke")]
#[path = "smoke/notebook_variables.rs"]
mod notebook_variables_probe;
#[path = "smoke/notebook_windows.rs"]
mod notebook_windows_probe;
#[path = "smoke/notifications.rs"]
mod notifications_probe;
#[path = "smoke/npm_scripts.rs"]
mod npm_scripts_probe;
#[path = "smoke/offline_rollback.rs"]
mod offline_rollback;
#[path = "smoke/output_views.rs"]
mod output_views;
#[path = "smoke/own_notebooks.rs"]
mod own_notebooks_probe;
#[path = "smoke/page_address.rs"]
mod page_address_probe;
#[path = "smoke/page_debug.rs"]
mod page_debug_probe;
#[path = "smoke/page_device.rs"]
mod page_device_probe;
#[path = "smoke/page_diffs.rs"]
mod page_diffs_probe;
#[cfg(not(target_os = "macos"))]
#[path = "smoke/page_keys.rs"]
mod page_keys_probe;
#[path = "smoke/page_rights.rs"]
mod page_rights_probe;
#[path = "smoke/page_search.rs"]
mod page_search_probe;
#[path = "smoke/page_windows.rs"]
mod page_windows_probe;
#[path = "smoke/pairs.rs"]
mod pairs_probe;
#[path = "smoke/panel_containers.rs"]
mod panel_containers_probe;
#[path = "smoke/panel_icon.rs"]
mod panel_icon_probe;
#[path = "smoke/part_helps.rs"]
mod part_helps_probe;
#[path = "smoke/parts.rs"]
mod parts_probe;
#[path = "smoke/paste_choices.rs"]
mod paste_choices_probe;
#[path = "smoke/pdf.rs"]
mod pdf_probe;
#[path = "smoke/peek.rs"]
mod peek_probe;
#[path = "smoke/php.rs"]
mod php_probe;
#[path = "smoke/places.rs"]
mod places_probe;
#[path = "smoke/player_diffs.rs"]
mod player_diffs_probe;
#[path = "smoke/players.rs"]
mod players_probe;
#[path = "smoke/playground.rs"]
mod playground_probe;
#[path = "smoke/point_marks.rs"]
mod point_marks_probe;
#[path = "smoke/ports.rs"]
mod ports_probe;
#[path = "smoke/problem_views.rs"]
mod problem_views;
#[path = "smoke/problems.rs"]
mod problems_probe;
#[path = "smoke/processes.rs"]
mod processes_probe;
#[path = "smoke/quick_access.rs"]
mod quick_access_probe;
#[path = "smoke/quick_diff.rs"]
mod quick_diff_probe;
#[path = "smoke/reach_bars.rs"]
mod reach_bars_probe;
#[path = "smoke/reach_notebook.rs"]
mod reach_notebook_probe;
#[path = "smoke/reach.rs"]
mod reach_probe;
#[cfg(windows)]
#[path = "smoke/real_input.rs"]
mod real_input;
#[path = "smoke/refactor_preview.rs"]
mod refactor_preview;
#[path = "smoke/references_view.rs"]
mod references_view_probe;
#[path = "smoke/related_tests.rs"]
mod related_tests_probe;
#[path = "smoke/remote_connection.rs"]
mod remote_connection_probe;
#[path = "smoke/remote_debug.rs"]
mod remote_debug_probe;
#[path = "smoke/remote_debuggers.rs"]
mod remote_debuggers_probe;
#[path = "smoke/remote_drops.rs"]
mod remote_drops_probe;
#[path = "smoke/remote_editors.rs"]
mod remote_editors_probe;
#[path = "smoke/remote_explorer.rs"]
mod remote_explorer_probe;
#[path = "smoke/remote_extension_shells.rs"]
mod remote_extension_shells_probe;
#[path = "smoke/remote_extensions.rs"]
mod remote_extensions_probe;
#[path = "smoke/remote_folder.rs"]
mod remote_folder_probe;
#[path = "smoke/remote_git.rs"]
mod remote_git_probe;
#[path = "smoke/remote_history.rs"]
mod remote_history_probe;
#[path = "smoke/remote_installs.rs"]
mod remote_installs_probe;
#[path = "smoke/remote_jumps.rs"]
mod remote_jumps_probe;
#[path = "smoke/remote_media.rs"]
mod remote_media_probe;
#[path = "smoke/remote_notebooks.rs"]
mod remote_notebooks_probe;
#[path = "smoke/remote_ports.rs"]
mod remote_ports_probe;
#[path = "smoke/remote_refactor.rs"]
mod remote_refactor_probe;
#[path = "smoke/remote_renderers.rs"]
mod remote_renderers_probe;
#[path = "smoke/remote_search.rs"]
mod remote_search_probe;
#[path = "smoke/remote_settings.rs"]
mod remote_settings_probe;
#[path = "smoke/remote_snippets.rs"]
mod remote_snippets_probe;
#[path = "smoke/remote_suggestions.rs"]
mod remote_suggestions_probe;
#[path = "smoke/remote_tasks.rs"]
mod remote_tasks_probe;
#[path = "smoke/remote_terminals.rs"]
mod remote_terminals_probe;
#[path = "smoke/remote_updates.rs"]
mod remote_updates_probe;
#[path = "smoke/rename_conflicts.rs"]
mod rename_conflicts;
#[path = "smoke/repl.rs"]
mod repl_probe;
#[path = "smoke/replacement.rs"]
mod replacement_probe;
#[path = "smoke/report_layout.rs"]
mod report_layout_probe;
#[path = "smoke/report.rs"]
mod report_probe;
#[path = "smoke/repositories.rs"]
mod repositories_probe;
#[path = "smoke/restricted.rs"]
mod restricted_probe;
#[path = "smoke/review_comments.rs"]
mod review_comments_probe;
#[path = "smoke/row_buttons.rs"]
mod row_buttons_probe;
#[path = "smoke/saved_search.rs"]
mod saved_search_probe;
#[path = "smoke/saving.rs"]
mod saving_probe;
#[path = "smoke/scm_graph.rs"]
mod scm_graph;
#[path = "smoke/scm_menus.rs"]
mod scm_menus_probe;
#[path = "smoke/screen_reader.rs"]
mod screen_reader_probe;
#[path = "smoke/scrolling.rs"]
mod scrolling_probe;
#[path = "smoke/search_cells.rs"]
mod search_cells;
#[path = "smoke/search_editor_options.rs"]
mod search_editor_options_probe;
#[path = "smoke/search_editor.rs"]
mod search_editor_probe;
#[path = "smoke/search_long.rs"]
mod search_long;
#[path = "smoke/search_program.rs"]
mod search_program_probe;
#[path = "smoke/search_view.rs"]
mod search_view;
#[path = "smoke/second_editor.rs"]
mod second_editor_probe;
#[path = "smoke/selecting.rs"]
mod selecting_probe;
#[path = "smoke/setting_notes.rs"]
mod setting_notes_probe;
#[path = "smoke/settings_commands.rs"]
mod settings_commands_probe;
#[path = "smoke/settings_facts.rs"]
mod settings_facts_probe;
#[path = "smoke/settings_files.rs"]
mod settings_files_probe;
#[path = "smoke/settings_page.rs"]
mod settings_page_probe;
#[path = "smoke/settings_rows.rs"]
mod settings_rows_probe;
#[path = "smoke/share_button.rs"]
mod share_button_probe;
#[path = "smoke/shortcuts_page.rs"]
mod shortcuts_page_probe;
#[path = "smoke/side_settings.rs"]
mod side_settings_probe;
#[path = "smoke/signals.rs"]
mod signals_probe;
#[path = "smoke/signed_registry.rs"]
pub(in crate::workbench) mod signed_registry;
#[path = "smoke/slow_saves.rs"]
mod slow_saves_probe;
#[path = "smoke/small_rest.rs"]
mod small_rest_probe;
#[path = "smoke/snippet_files.rs"]
mod snippet_files_probe;
#[path = "smoke/snooze.rs"]
mod snooze_probe;
#[path = "smoke/speed.rs"]
mod speed_probe;
#[path = "smoke/sticky.rs"]
mod sticky_probe;
#[path = "smoke/sticky_trees.rs"]
mod sticky_trees_probe;
#[path = "smoke/stops.rs"]
mod stops_probe;
#[path = "smoke/submodules.rs"]
mod submodules_probe;
#[path = "smoke/suggestions.rs"]
mod suggestions_probe;
#[cfg(any(windows, target_os = "macos"))]
#[path = "smoke/system_drag.rs"]
mod system_drag_probe;
#[path = "smoke/system_look.rs"]
mod system_look_probe;
#[path = "smoke/tab_focus.rs"]
mod tab_focus_probe;
#[path = "smoke/tab_keys.rs"]
mod tab_keys_probe;
#[path = "smoke/tab_options.rs"]
mod tab_options_probe;
#[path = "smoke/tabs.rs"]
mod tabs_probe;
#[path = "smoke/task_commands.rs"]
mod task_commands;
#[path = "smoke/task_list.rs"]
mod task_list;
mod task_looks;
#[path = "smoke/terminal_commands.rs"]
mod terminal_commands_probe;
#[path = "smoke/terminal_echo.rs"]
mod terminal_echo_probe;
#[path = "smoke/terminal_environment.rs"]
mod terminal_environment_probe;
#[path = "smoke/terminal_keys.rs"]
mod terminal_keys_probe;
#[path = "smoke/terminal_links.rs"]
mod terminal_links_probe;
#[path = "smoke/terminal_look.rs"]
mod terminal_look_probe;
#[path = "smoke/terminal_pictures.rs"]
mod terminal_pictures_probe;
#[path = "smoke/terminal_signs.rs"]
mod terminal_signs_probe;
#[path = "smoke/terminal_start.rs"]
mod terminal_start_probe;
#[path = "smoke/terminal_suggest.rs"]
pub(super) mod terminal_suggest_probe;
#[path = "smoke/terminal_tools.rs"]
mod terminal_tools_probe;
#[path = "smoke/terminal_windows.rs"]
mod terminal_windows_probe;
#[path = "smoke/test_commands.rs"]
mod test_commands_probe;
#[path = "smoke/test_marks.rs"]
mod test_marks_probe;
#[path = "smoke/test_notes.rs"]
mod test_notes_probe;
#[path = "smoke/test_results.rs"]
mod test_results_probe;
#[path = "smoke/test_view.rs"]
mod test_view_probe;
#[path = "smoke/text_drag.rs"]
mod text_drag_probe;
#[path = "smoke/textmate.rs"]
mod textmate_probe;
#[path = "smoke/texts.rs"]
mod texts_probe;
#[path = "smoke/themes.rs"]
mod themes_probe;
#[path = "smoke/title_bar.rs"]
mod title_bar_probe;
#[path = "smoke/tracking.rs"]
mod tracking_probe;
#[path = "smoke/trees.rs"]
mod trees_probe;
#[path = "smoke/trust_page.rs"]
mod trust_page_probe;
#[path = "smoke/typescript.rs"]
mod typescript_probe;
#[path = "smoke/typescript_projects.rs"]
mod typescript_projects_probe;
#[path = "smoke/typing.rs"]
mod typing_probe;
#[path = "smoke/typography.rs"]
mod typography_probe;
#[path = "smoke/undo_all.rs"]
mod undo_all;
#[path = "smoke/undo_files.rs"]
mod undo_files;
#[path = "smoke/unopened.rs"]
mod unopened_probe;
#[path = "smoke/updates.rs"]
mod updates_probe;
#[path = "smoke/versions.rs"]
mod versions_probe;
#[path = "smoke/view_containers.rs"]
mod view_containers_probe;
#[path = "smoke/view_keys.rs"]
mod view_keys_probe;
#[path = "smoke/view_menus.rs"]
mod view_menus_probe;
#[path = "smoke/views_welcome.rs"]
mod views_welcome_probe;
#[path = "smoke/walkthroughs.rs"]
mod walkthroughs_probe;
#[path = "smoke/whitespace.rs"]
mod whitespace_probe;
#[path = "smoke/window_bars.rs"]
mod window_bars_probe;
#[path = "smoke/window_colors.rs"]
mod window_colors_probe;
#[path = "smoke/window_options.rs"]
mod window_options_probe;
#[path = "smoke/window_parts.rs"]
mod window_parts_probe;
#[path = "smoke/window_texts.rs"]
mod window_texts_probe;
#[path = "smoke/word_wrap.rs"]
mod word_wrap_probe;
#[path = "smoke/working_sets.rs"]
mod working_sets;
#[path = "smoke/zen.rs"]
mod zen_probe;

#[path = "smoke/extension_limits.rs"]
mod extension_limits_probe;
#[path = "smoke/restricted_extensions.rs"]
mod restricted_extensions_probe;
#[path = "smoke/wait.rs"]
pub(crate) mod wait_probe;
#[path = "smoke/web_extensions.rs"]
mod web_extensions_probe;

/// A command of a workflow in a process of its own.
pub(crate) fn command_line() -> Option<i32> {
    super::windows::probe::command_line::child()
}

async fn exercise_renderer(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
) {
    use base64::prelude::*;
    let notebook = root.join("chart.gpnb");
    let data = BASE64_STANDARD.encode(r#"{"title":"Completion","value":70}"#);
    let output = json!([{"mime":"application/vnd.test.chart", "base64":data}]);
    fs::write(
        &notebook,
        json!({"cells":[{"language":"plaintext","text":"progress","outputs":[output]}]})
            .to_string(),
    )
    .unwrap();
    let count = view.read_with(cx, |app, _| app.tabs.len());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&notebook, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(_))
    ));
    handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    // The fixture sends this message only after its DOM progress element
    // was created and createRendererMessaging round-tripped via the editor.
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("Chart renderer ready")));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("runCell"), w, cx))
        .unwrap();
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),Some(Tab::Notebook(book)) if book.has_output("PROGRESS") && !book.has_renderer())
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("save"), w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.tabs[app.active]
        .dirty());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("close"), w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs.len() == count);
    let metrics = root.join("metrics.gpchart");
    fs::write(&metrics, r#"["application/vnd.test.chart"]"#).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&metrics, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.has_renderer()
    ));
    handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    // Only the extending module can signal after the kernel preload receives
    // its scoped reply, lazy formatter activation and the parent's DOM update.
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("Decorated 70%")));
    view.read_with(cx, |app, _| {
        assert!(
            app.output
                .iter()
                .any(|line| line.contains("Broken optional extension"))
        )
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("close"), w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs.len() == count);
    println!(
        "Verified renderer inheritance, kernel preloads, messaging, failure isolation and output replacement."
    );
}

// A native popup blocks the event loop on macOS. Build the menu in the normal
// reply handler, then dispatch the same GPUI action as selecting its submenu.
/// The names in the list of suggestions, best first.
fn suggested(app: &Workbench) -> Vec<&str> {
    let model = app.completion.model();
    let rows = model
        .iter()
        .flat_map(|model| (0..model.rows.len()).filter_map(|ix| model.row(ix)));
    rows.map(|item| item.data.label.as_str()).collect()
}

pub(super) fn select_tab_command(
    items: &[host::MenuEntry],
    tab_id: &str,
    w: &mut Window,
    cx: &mut App,
) {
    let tools = items.iter().find(|item| item.title == "Tab Tools").unwrap();
    let item = tools
        .children
        .iter()
        .find(|item| item.id.as_deref() == Some("menus.tab"))
        .unwrap();
    assert_ne!(item.enabled & item.visible & 1, 0);
    w.dispatch_action(
        Box::new(tabs::TabAction::Extension(
            tab_id.into(),
            item.id.clone().unwrap(),
            false,
        )),
        cx,
    );
}

async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: Entity<Workbench>,
    root: PathBuf,
    file: PathBuf,
    cx: &mut gpui::AsyncApp,
) {
    macro_rules! wait_for {
        ($predicate:expr) => {
            wait_until!(view, cx, $predicate)
        };
    }
    if std::env::var_os("CODE_GPUI_GIT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.git-consumer"));
        view.read_with(cx, |app, _| app.execute("fixture.git.inspect"));
        let snapshot = |app: &Workbench| {
            app.output.iter().rev().find_map(|line| {
                let start = line.find(r#"{"name":"Code GPUI Git"#)?;
                serde_json::from_str::<Value>(&line[start..]).ok()
            })
        };
        wait_for!(|app: &Workbench, _: &App| snapshot(app)
            .is_some_and(|v| v["lookup"] == true && v["commit"].is_string() && v["changes"] == 0));
        let path = root.join("git-event.txt");
        fs::write(&path, "new file").unwrap();
        view.read_with(cx, |app, _| app.execute("fixture.git.refresh"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("\"refreshed\"")));
        view.read_with(cx, |app, _| app.execute("fixture.git.inspect"));
        wait_for!(
            |app: &Workbench, _: &App| snapshot(app).is_some_and(|v| v["same"] == true
                && v["changes"].as_u64() >= Some(1)
                && v["work"]
                    .as_array()
                    .is_some_and(|items| items.contains(&json!([path, 7]))))
        );
        println!(
            "Verified native Git discovery, repository identity and an extension worktree change event."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_CLI_PROBE").is_some() {
        return cli_probe::exercise(&view, &root, cx).await;
    }
    if std::env::var_os("CODE_GPUI_POWER_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.power-test"));
        view.read_with(cx, |app, _| app.execute("demo.state"));
        wait_for!(|app: &Workbench, _: &App| app.output.iter().any(|line| {
            let Some(pos) = line.find("[\"") else {
                return false;
            };
            let Ok((state, _, _, thermal)) =
                serde_json::from_str::<(String, u32, bool, String)>(&line[pos..])
            else {
                return false;
            };
            matches!(state.as_str(), "idle" | "active" | "locked")
                && (!cfg!(target_os = "macos")
                    || matches!(
                        thermal.as_str(),
                        "nominal" | "fair" | "serious" | "critical"
                    ))
        }));
        println!("Verified read-only native power queries through the extension host.");
        return;
    }
    if std::env::var_os("CODE_GPUI_MODAL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("uiTest.modal"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["modal",true,2,true]"#)));
        view.read_with(cx, |app, _| app.execute("uiTest.model"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["model",null,true,"hello"]"#)));
        view.read_with(cx, |app, cx| {
            assert!(app.picker.is_none());
            modal::verify(cx);
        });
        println!(
            "Verified modal prompts, button roles, original MessageItem identity, model consent and tool approval."
        );
        return;
    }
    let draw = |cx: &mut gpui::AsyncApp, snapshot: &str| {
        handle
            .update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                screen_reader_probe::check_names(window);
                reach_probe::collect(window);
                if !snapshot.is_empty() {
                    window
                        .render_to_image()
                        .unwrap()
                        .save(format!("target/smoke/{snapshot}.png"))
                        .unwrap();
                }
            })
            .unwrap();
    };
    let drag_with = |cx: &mut gpui::AsyncApp, x, y, to_x, to_y, modifiers: gpui::Modifiers| {
        handle
            .update(cx, |_, w, cx| {
                use gpui::{
                    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point,
                };
                w.draw(cx).clear(cx);
                let left = MouseButton::Left;
                let position = point(px(x), px(y));
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: left,
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: point(px(x + 8.), px(y)),
                        pressed_button: Some(left),
                        ..Default::default()
                    }),
                    cx,
                );
                w.draw(cx).clear(cx);
                let end = point(px(to_x), px(to_y));
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: end,
                        pressed_button: Some(left),
                        modifiers,
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: left,
                        position: end,
                        click_count: 1,
                        modifiers,
                    }),
                    cx,
                );
            })
            .unwrap();
    };
    let drag = |cx: &mut gpui::AsyncApp, x, y, to_x, to_y| {
        drag_with(cx, x, y, to_x, to_y, gpui::Modifiers::default());
    };
    // The middle of a row in a tree that an extension adds to Explorer.
    let tree_row = |cx: &mut gpui::AsyncApp, id: &str, row: f32| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let top = app.view_locations.panes.bounds.borrow()[id].top();
            f32::from(top) + explorer::sections::HEADER + (row + 0.5) * explorer::sections::ROW
        })
    };
    let modified_click = |cx: &mut gpui::AsyncApp, x, y, click_count, modifiers| {
        use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point};
        let position = point(px(x), px(y));
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        click_count,
                        modifiers,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        click_count,
                        modifiers,
                    }),
                    cx,
                );
            })
            .unwrap();
    };

    let click_count = |cx: &mut gpui::AsyncApp, x, y, count| {
        modified_click(cx, x, y, count, gpui::Modifiers::default());
    };
    let click = |cx: &mut gpui::AsyncApp, x, y| click_count(cx, x, y, 1);
    let click_extension = |cx: &mut gpui::AsyncApp, target: &str| {
        view.update(cx, |app, cx| {
            let Tab::Extension(page) = &mut app.tabs[app.active] else {
                panic!("Expected an extension preview");
            };
            page.button_bounds.clear();
            cx.notify();
        });
        draw(cx, "");
        let center = view.read_with(cx, |app, _| {
            let Tab::Extension(page) = &app.tabs[app.active] else {
                panic!("Expected an extension preview");
            };
            let bounds = page
                .button_bounds
                .get(target)
                .unwrap_or_else(|| panic!("Missing extension button {target}"));
            assert!(!bounds.is_empty(), "Extension button {target} is clipped");
            bounds.center()
        });
        click(cx, f32::from(center.x), f32::from(center.y));
    };
    let key = |cx: &mut gpui::AsyncApp, key: &'static str| {
        draw(cx, "");
        handle
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(keystroke(key, cx), cx)
            })
            .unwrap();
    };
    draw(cx, "");
    if std::env::var_os("CODE_GPUI_SMOKE_READER").is_some() {
        screen_reader_probe::ask_for_tree(&view, cx, &draw).await;
    }
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    if std::env::var_os("CODE_GPUI_ROUTING_PROBE").is_some() {
        routing::probe::exercise(&view, &root, &file, cx).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PANEL_POSITION_PROBE").is_some() {
        panel_position::probe::exercise(&view, cx, draw, key, drag);
        return;
    }
    if std::env::var_os("CODE_GPUI_MOVE_VIEWS_PROBE").is_some() {
        view_locations::probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_TERMINAL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.editor-terminal"));
        terminals::editor::probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_PROFILES_PROBE").is_some() {
        terminals::profiles::probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_VERSIONS_PROBE").is_some() {
        versions_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_COMMANDS_PROBE").is_some() {
        extension_commands_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_CHECKS_PROBE").is_some() {
        extension_checks_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_FIND_PROBE").is_some() {
        extension_find_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_ADDRESS_PROBE").is_some() {
        page_address_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_DEVICE_PROBE").is_some() {
        page_device_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_SEARCH_PROBE").is_some() {
        page_search_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(drawn_pages)]
    if std::env::var_os("CODE_GPUI_DRAWN_PAGES_PROBE").is_some() {
        drawn_pages_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_PAGE_KEYS_PROBE").is_some() {
        page_keys_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_RIGHTS_PROBE").is_some() {
        page_rights_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_PROGRAM_PROBE").is_some() {
        search_program_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SYSTEM_PROXY_PROBE").is_some() {
        system_proxy_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NO_KEYRING_PROBE").is_some() {
        no_keyring_probe::exercise(handle, &view, &root, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PROXY_AUTH_PROBE").is_some() {
        proxy_auth_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ACCOUNTS_PROBE").is_some() {
        accounts_probe::exercise(handle, &view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SITES_PROBE").is_some() {
        sites_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DISPLAY_LANGUAGE_PROBE").is_some() {
        display_language_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MENU_KEY_PROBE").is_some() {
        menu_key_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_KEY_MENUS_PROBE").is_some() {
        key_menus_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LINE_READING_PROBE").is_some() {
        line_reading_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TOOLBARS_PROBE").is_some() {
        toolbars_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REACH_PROBE").is_some() {
        reach_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REACH_BARS_PROBE").is_some() {
        reach_bars_probe::exercise(handle, &view, &root, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REACH_NOTEBOOK_PROBE").is_some() {
        reach_notebook_probe::exercise(handle, &view, &root, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_RECOMMENDATIONS_PROBE").is_some() {
        extension_recommendations_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_FILTERS_PROBE").is_some() {
        extension_filters_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_VIEWS_PROBE").is_some() {
        extension_views_probe::exercise(handle, &view, &root, cx, draw, key, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_MENUS_PROBE").is_some() {
        extension_menus_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_UPDATES_PROBE").is_some() {
        extension_updates_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_SECTIONS_PROBE").is_some() {
        extension_sections_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ALLOWED_EXTENSIONS_PROBE").is_some() {
        allowed_extensions_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_POLICIES_PROBE").is_some() {
        policies_probe::exercise(&view, &root, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LATE_EXTENSIONS_PROBE").is_some() {
        late_extensions_probe::exercise(handle, &root, &view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_NEEDS_PROBE").is_some() {
        extension_needs_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_PAGE_PROBE").is_some() {
        extension_page_probe::exercise(&view, cx, draw, click_extension, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_REQUESTS_PROBE").is_some() {
        extension_requests_probe::exercise(&root, &view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_BULK_UPDATES_PROBE").is_some() {
        bulk_probe::exercise(&view, cx, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_PROFILES_PROBE").is_some() {
        extension_profiles::exercise(&view, &root, cx, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_OFFLINE_ROLLBACK_PROBE").is_some() {
        offline_rollback::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_SETTINGS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app
            .preferences
            .iter()
            .any(|p| p.key == "fixtureUi.width"));
        view.read_with(cx, |app, _| app.execute("fixtureUi.inspect"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Fixture width 6")));
        settings::probe::edit(&view, cx, draw, key);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Fixture width 9")));
        settings::probe::reset(&view, cx, key);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .filter(|line| line.contains("Fixture width 6"))
            .count()
            >= 2);
        settings::probe::edit_group(&view, cx, draw, key);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Fixture width 10")));
        settings::probe::reset_group(&view, cx, key);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Fixture width 8")));
        settings::probe::collections(&view, cx, draw, key);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("green,blue · em 4")));
        println!(
            "Verified contributed settings, lists, objects, exclusion maps, language overrides, validation, inheritance and reset."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SHORTCUTS_PROBE").is_some() {
        menus::shortcuts::probe::exercise(&view, cx, draw, key);
        return;
    }
    if std::env::var_os("CODE_GPUI_MERGE_EDITOR_PROBE").is_some() {
        merge_editor_probe::exercise(&view, &root, &file, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MERGE_MARKS_PROBE").is_some() {
        merge_marks_probe::exercise(&view, cx, &file, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MERGE_SIDES_PROBE").is_some() {
        merge_sides_probe::exercise(&view, &root, &file, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_RENAME_PROBE").is_some() {
        git_merge_probe::renames(&view, &root, &file, cx, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_MERGE_DELETE_PROBE").is_some() {
        git_merge_probe::file_choices(&view, &root, &file, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_MERGE_PROBE").is_some() {
        git_merge_probe::exercise(&view, &root, &file, cx, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_PARTIAL_PROBE").is_some() {
        git_partial_probe::exercise(&view, &root, &file, cx, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_ACTIONS_PROBE").is_some() {
        git_actions_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_LISTS_PROBE").is_some() {
        git_lists_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_SELECTION_PROBE").is_some() {
        explorer_selection::exercise(&view, cx, &root, draw, key, modified_click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_VIEWS_PROBE").is_some() {
        explorer_views::exercise(&view, cx, &root, draw, key, modified_click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_QUICK_ACCESS_PROBE").is_some() {
        quick_access_probe::exercise(&view, handle, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FIND_PROBE").is_some() {
        find_probe::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SELECTING_PROBE").is_some() {
        selecting_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEXT_DRAG_PROBE").is_some() {
        text_drag_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_SYSTEM_DRAG_PROBE").is_some() {
        system_drag_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SLOW_SAVES_PROBE").is_some() {
        slow_saves_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PARTS_PROBE").is_some() {
        parts_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ARRANGE_PROBE").is_some() {
        arrange_probe::exercise(&view, cx, draw, key, click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CARDS_PROBE").is_some() {
        cards_probe::exercise(&view, cx, draw, key, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTIFICATIONS_PROBE").is_some() {
        notifications_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_RESTRICTED_PROBE").is_some() {
        restricted_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WINDOW_OPTIONS_PROBE").is_some() {
        window_options_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SPEED_RUN").is_some() {
        speed_probe::exercise(handle, &view, cx).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_EDITORS_PROBE").is_some() {
        extension_editors_probe::exercise(&view, cx, draw, &root).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_PAGES_PROBE").is_some() {
        extension_pages_probe::exercise(&view, cx, draw, &root).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_SHELLS_PROBE").is_some() {
        extension_shells_probe::exercise(&view, cx, draw, &root).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FILE_MARKS_PROBE").is_some() {
        file_marks_probe::exercise(handle, &view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_TREES_PROBE").is_some() {
        extension_trees_probe::exercise(&view, cx, draw, key, modified_click, handle).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TREES_PROBE").is_some() {
        trees_probe::exercise(&view, cx, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_STICKY_TREES_PROBE").is_some() {
        sticky_trees_probe::exercise(&view, cx, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LISTS_PROBE").is_some() {
        lists_probe::exercise(&view, cx, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LIST_BARS_PROBE").is_some() {
        list_bars_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TREE_FINDING_PROBE").is_some() {
        tree_finding_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CRUMBS_PROBE").is_some() {
        crumbs_probe::exercise(&view, cx, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_VIEW_CONTAINERS_PROBE").is_some() {
        view_containers_probe::exercise(&view, cx, draw, key, click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PANEL_CONTAINERS_PROBE").is_some() {
        panel_containers_probe::exercise(&view, cx, draw, key, click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MOVE_CONTAINERS_PROBE").is_some() {
        move_containers_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DRAG_CONTAINERS_PROBE").is_some() {
        drag_containers_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DRAGGING_PROBE").is_some() {
        dragging_probe::exercise(handle, &view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_POINTING_PROBE").is_some() {
        pointing_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_HIDDEN_BUTTONS_PROBE").is_some() {
        hidden_buttons_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ROW_BUTTONS_PROBE").is_some() {
        row_buttons_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_VIEW_MENUS_PROBE").is_some() {
        view_menus_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SCM_MENUS_PROBE").is_some() {
        scm_menus_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_MENUS_PROBE").is_some() {
        debug_menus_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_VIEW_KEYS_PROBE").is_some() {
        view_keys_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPOSING_PROBE").is_some() {
        composing_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LINKED_EDITING_PROBE").is_some() {
        linked_editing_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_BUILTIN_VIEWS_PROBE").is_some() {
        builtin_views_probe::exercise(&view, cx, draw, key, click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_INNER_VIEWS_PROBE").is_some() {
        inner_views_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PLAYGROUND_PROBE").is_some() {
        playground_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WALKTHROUGHS_PROBE").is_some() {
        walkthroughs_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_VIEWS_WELCOME_PROBE").is_some() {
        views_welcome_probe::exercise(&view, &root, cx, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARISONS_PROBE").is_some() {
        comparisons_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_WORDS_PROBE").is_some() {
        diff_words_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_SELECTION_PROBE").is_some() {
        diff_selection_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARED_SIDES_PROBE").is_some() {
        compared_sides_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARED_READING_PROBE").is_some() {
        compared_reading_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MOVED_PAGES_PROBE").is_some() {
        moved_pages_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_MOVES_PROBE").is_some() {
        diff_moves_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_SPLIT_PROBE").is_some() {
        diff_split_probe::exercise(handle, &view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FILE_LIST_PROBE").is_some() {
        file_list_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_VIEWER_PROBE").is_some() {
        diff_viewer_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_TEXTS_PROBE").is_some() {
        comparison_texts_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_ORIGINAL_PROBE").is_some() {
        comparison_original_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_EDITING_PROBE").is_some() {
        comparison_editing_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PROPOSALS_PROBE").is_some() {
        proposals_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SIDE_COMMENTS_PROBE").is_some() {
        side_comments_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LIST_MARKS_PROBE").is_some() {
        list_marks_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LIST_EDITING_PROBE").is_some() {
        list_editing_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_HIDING_PROBE").is_some() {
        comparison_hiding_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPARISON_SCOPES_PROBE").is_some() {
        comparison_scopes_probe::exercise(handle, &view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CONFORM_PROBE").is_some() {
        conform_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SECOND_EDITOR_PROBE").is_some() {
        second_editor_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WINDOW_TEXTS_PROBE").is_some() {
        window_texts_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CHANGES_VIEW_PROBE").is_some() {
        changes_view_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_COMMITS_PROBE").is_some() {
        git_commits_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_FINDING_PROBE").is_some() {
        git_finding_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_API_PROBE").is_some() {
        git_api_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_ASKING_PROBE").is_some() {
        git_asking_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_START_PROBE").is_some() {
        git_start_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_DETAILS_PROBE").is_some() {
        git_details_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_ARTIFACTS_PROBE").is_some() {
        git_artifacts_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_CARDS_PROBE").is_some() {
        git_cards_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_COMPARE_PROBE").is_some() {
        git_compare_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_TOGETHER_PROBE").is_some() {
        git_together_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GIT_SYNC_PROBE").is_some() {
        git_sync_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REPOSITORIES_PROBE").is_some() {
        repositories_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WORKING_SETS_PROBE").is_some() {
        working_sets::exercise(handle, &view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SCM_GRAPH_PROBE").is_some() {
        scm_graph::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_QUICK_DIFF_PROBE").is_some() {
        quick_diff_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_KEYS_PROBE").is_some() {
        notebook_cells_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CASES_PROBE").is_some() {
        notebook_cases_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_JUPYTER_PROBE").is_some() {
        jupyter_probe::exercise(&view, cx, &root, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_DIFFS_PROBE").is_some() {
        page_diffs_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SIDE_SETTINGS_PROBE").is_some() {
        side_settings_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PDF_PROBE").is_some() {
        pdf_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PLAYER_DIFFS_PROBE").is_some() {
        player_diffs_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PLAYERS_PROBE").is_some() {
        players_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CAROUSEL_PROBE").is_some() {
        carousel_probe::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MULTI_DIFF_PROBE").is_some() {
        multi_diff_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_IMAGE_DIFFS_PROBE").is_some() {
        image_diffs_probe::exercise(&view, cx, &root, draw, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_IMAGES_PROBE").is_some() {
        images_probe::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_PATHS_PROBE").is_some() {
        notebook_paths_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_OWN_NOTEBOOKS_PROBE").is_some() {
        own_notebooks_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FILES_PROBE").is_some() {
        notebook_files_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FOLLOWS_PROBE").is_some() {
        notebook_follows_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FIND_PROBE").is_some() {
        notebook_find_probe::exercise(&view, cx, &root, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_INTERACTIVE_PROBE").is_some() {
        interactive_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REPL_PROBE").is_some() {
        repl_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_VARIABLES_PROBE").is_some() {
        notebook_variables_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FORMAT_PROBE").is_some() {
        notebook_format_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_AUTO_SAVES_PROBE").is_some() {
        auto_saves_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_COMPARE_PROBE").is_some() {
        notebook_compare_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_LAYOUT_PROBE").is_some() {
        notebook_layout_probe::exercise(handle, &view, cx, &root, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_FOLDS_PROBE").is_some() {
        notebook_folds_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_PEEK_PROBE").is_some() {
        notebook_peek_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_DEBUG_PROBE").is_some() {
        notebook_debug_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_COLORS_PROBE").is_some() {
        notebook_colors_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_TYPING_PROBE").is_some() {
        notebook_typing_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_PASTE_PROBE").is_some() {
        notebook_paste_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_LONG_PROBE").is_some() {
        notebook_long_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_TALL_PROBE").is_some() {
        notebook_tall_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_UNDO_PROBE").is_some() {
        notebook_undo_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CURSORS_PROBE").is_some() {
        notebook_cursors_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_OUTPUTS_PROBE").is_some() {
        notebook_outputs_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_EDITORS_PROBE").is_some() {
        notebook_editors_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_WINDOWS_PROBE").is_some() {
        notebook_windows_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_LOOK_PROBE").is_some() {
        notebook_look_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_OUTLINE_PROBE").is_some() {
        notebook_outline_probe::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIAGRAMS_PROBE").is_some() {
        diagrams_probe::exercise(handle, &view, cx, &root, draw, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FORMULAS_PROBE").is_some() {
        formulas_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CELL_LINKS_PROBE").is_some() {
        cell_links_probe::exercise(handle, &view, cx, &root, draw, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_CONNECTION_PROBE").is_some() {
        remote_connection_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EXPLORER_PROBE").is_some() {
        remote_explorer_probe::exercise(&view, cx, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EXTENSIONS_PROBE").is_some() {
        remote_extensions_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_HISTORY_PROBE").is_some() {
        remote_history_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SNIPPETS_PROBE").is_some() {
        remote_snippets_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_REFACTOR_PROBE").is_some() {
        remote_refactor_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_JUMPS_PROBE").is_some() {
        remote_jumps_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_PORTS_PROBE").is_some() {
        remote_ports_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_DEBUG_PROBE").is_some() {
        remote_debug_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_DEBUGGERS_PROBE").is_some() {
        remote_debuggers_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SEARCH_PROBE").is_some() {
        remote_search_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_TASKS_PROBE").is_some() {
        remote_tasks_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SUGGESTIONS_PROBE").is_some() {
        remote_suggestions_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EXTENSION_SHELLS_PROBE").is_some() {
        remote_extension_shells_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_TERMINALS_PROBE").is_some() {
        remote_terminals_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_INSTALLS_PROBE").is_some() {
        remote_installs_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_UPDATES_PROBE").is_some() {
        remote_updates_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_GIT_PROBE").is_some() {
        remote_git_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_FOLDER_PROBE").is_some() {
        remote_folder_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CUSTOM_RESTORE_PROBE").is_some() {
        custom_restore_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_EDITORS_PROBE").is_some() {
        remote_editors_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_NOTEBOOKS_PROBE").is_some() {
        remote_notebooks_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_DROPS_PROBE").is_some() {
        remote_drops_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_RENDERERS_PROBE").is_some() {
        remote_renderers_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_MEDIA_PROBE").is_some() {
        remote_media_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REMOTE_SETTINGS_PROBE").is_some() {
        remote_settings_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_UNOPENED_PROBE").is_some() {
        unopened_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_FILES_PROBE").is_some() {
        settings_files_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_COMMANDS_PROBE").is_some() {
        settings_commands_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COLOR_THEMES_PROBE").is_some() {
        color_themes_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WINDOW_COLORS_PROBE").is_some() {
        window_colors_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_LISTS_PROBE").is_some() {
        extension_lists_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FILE_DIALOGS_PROBE").is_some() {
        file_dialogs_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_THEMES_PROBE").is_some() {
        themes_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_WINDOWS_PROBE").is_some() {
        editor_windows_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_WINDOWS_PROBE").is_some() {
        page_windows_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EVERY_WINDOW_PROBE").is_some() {
        every_window_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WINDOW_BARS_PROBE").is_some() {
        window_bars_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REPORT_PROBE").is_some() {
        report_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REPORT_LAYOUT_PROBE").is_some() {
        report_layout_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PROCESSES_PROBE").is_some() {
        processes_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_HOST_TOOLS_PROBE").is_some() {
        host_tools_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_LIMITS_PROBE").is_some() {
        extension_limits_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FACES_PROBE").is_some() {
        faces::exercise(&view, cx, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FILE_EDITS_PROBE").is_some() {
        file_edits::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_API_TESTS").is_some() {
        api_tests::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COLOR_SAMPLES").is_some() {
        color_samples::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_RESTRICTED_EXTENSIONS_PROBE").is_some() {
        restricted_extensions_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WEB_EXTENSIONS_PROBE").is_some() {
        web_extensions_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEVELOPER_PROBE").is_some() {
        developer_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PART_HELPS_PROBE").is_some() {
        part_helps_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ACCESSIBLE_VIEW_PROBE").is_some() {
        accessible_view_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SCREEN_READER_PROBE").is_some() {
        screen_reader_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SIGNALS_PROBE").is_some() {
        signals_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CONFLICT_ACTIONS_PROBE").is_some() {
        conflict_actions_probe::exercise(&root, &view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_EDITING_PROBE").is_some() {
        extension_editing_probe::exercise(&root, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CONFIGURATION_FILES_PROBE").is_some() {
        configuration_files_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_DEBUG_PROBE").is_some() {
        extension_debug_probe::exercise(&root, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_JS_DEBUG_PROBE").is_some() {
        js_debug_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SHARE_BUTTON_PROBE").is_some() {
        share_button_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_JS_PROFILE_PROBE").is_some() {
        js_profile_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAGE_DEBUG_PROBE").is_some() {
        page_debug_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NPM_SCRIPTS_PROBE").is_some() {
        npm_scripts_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PHP_PROBE").is_some() {
        php_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REFERENCES_VIEW_PROBE").is_some() {
        references_view_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LANGUAGES_PROBE").is_some() {
        languages_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_UPDATES_PROBE").is_some() {
        updates_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_PAGE_PROBE").is_some() {
        settings_page_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SETTING_NOTES_PROBE").is_some() {
        setting_notes_probe::exercise(&view, cx, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_ROWS_PROBE").is_some() {
        settings_rows_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SETTINGS_FACTS_PROBE").is_some() {
        settings_facts_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SUBMODULES_PROBE").is_some() {
        submodules_probe::exercise(handle, &view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_OLD_SETTINGS_PROBE").is_some() {
        old_settings_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEFAULT_KEYS_PROBE").is_some() {
        default_keys_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_KEY_COMMANDS_PROBE").is_some() {
        key_commands_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_KEY_ARGUMENTS_PROBE").is_some() {
        key_arguments_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_KEY_PLACES_PROBE").is_some() {
        key_places_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SHORTCUTS_PAGE_PROBE").is_some() {
        shortcuts_page_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TITLE_BAR_PROBE").is_some() {
        title_bar_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TRUST_PAGE_PROBE").is_some() {
        trust_page_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TAB_FOCUS_PROBE").is_some() {
        tab_focus_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SMALL_REST_PROBE").is_some() {
        small_rest_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TAB_KEYS_PROBE").is_some() {
        tab_keys_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CHOSEN_TABS_PROBE").is_some() {
        chosen_tabs_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TAB_OPTIONS_PROBE").is_some() {
        tab_options_probe::exercise(&view, cx, &root, draw, click, drag_with).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MODAL_EDITOR_PROBE").is_some() {
        let drag = |cx: &mut gpui::AsyncApp, from: [f32; 2], to: [f32; 2]| {
            drag(cx, from[0], from[1], to[0], to[1]);
        };
        modal_editor_probe::exercise(&view, cx, &root, draw, key, click_count, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PASTE_CHOICES_PROBE").is_some() {
        paste_choices_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DOCS_PICTURES_PROBE").is_some() {
        docs_pictures_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SYSTEM_LOOK_PROBE").is_some() {
        system_look_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WINDOW_PARTS_PROBE").is_some() {
        window_parts_probe::exercise(&view, cx, &root, draw, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDGE_CORNERS_PROBE").is_some() {
        edge_corners_probe::exercise(&view, cx, &root, draw, drag, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LANGUAGE_DETECTION_PROBE").is_some() {
        detection_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_KIND_PROBE").is_some() {
        editor_kind_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CONDITIONS_PROBE").is_some() {
        let click = |cx: &mut gpui::AsyncApp, x, y, held| modified_click(cx, x, y, 1, held);
        conditions_probe::exercise(handle, &view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CONDITION_NAMES_PROBE").is_some() {
        condition_names_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EVERY_MENU_PROBE").is_some() {
        every_menu_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MENU_PLACES_PROBE").is_some() {
        menu_places_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_HALVES_PROBE").is_some() {
        let drag = |cx: &mut gpui::AsyncApp, from: [f32; 2], to: [f32; 2]| {
            drag(cx, from[0], from[1], to[0], to[1]);
        };
        halves_probe::exercise(&view, cx, &root, draw, key, click_count, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DECORATION_HOVERS_PROBE").is_some() {
        decoration_hovers_probe::exercise(handle, &view, cx, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_HINT_PARTS_PROBE").is_some() {
        hint_parts_probe::exercise(handle, &view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MENU_TABLE_PROBE").is_some() {
        menu_table_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_MENUS_PROBE").is_some() {
        editor_menus_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MORE_EDITORS_PROBE").is_some() {
        more_editors_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DECORATION_PLACES_PROBE").is_some() {
        decoration_places_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DECORATION_LOOKS_PROBE").is_some() {
        decoration_looks_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CONTROL_LETTERS_PROBE").is_some() {
        control_letters_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MAP_HEADERS_PROBE").is_some() {
        map_headers_probe::exercise(&view, cx, draw, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LINE_ENDS_PROBE").is_some() {
        line_ends_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WORD_WRAP_PROBE").is_some() {
        word_wrap_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SNOOZE_PROBE").is_some() {
        snooze_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FAR_TABS_PROBE").is_some() {
        far_tabs_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_INLINE_EDITS_PROBE").is_some() {
        inline_edits_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LARGE_FILES_PROBE").is_some() {
        large_files_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LOOKALIKES_PROBE").is_some() {
        lookalikes_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LEFTOVERS_PROBE").is_some() {
        leftovers_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_KEYS_PROBE").is_some() {
        terminal_keys_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_SUGGEST_PROBE").is_some() {
        terminal_suggest_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_SIGNS_PROBE").is_some() {
        terminal_signs_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_ENVIRONMENT_PROBE").is_some() {
        terminal_environment_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_ECHO_PROBE").is_some() {
        terminal_echo_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_PICTURES_PROBE").is_some() {
        terminal_pictures_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_TOOLS_PROBE").is_some() {
        terminal_tools_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_WINDOWS_PROBE").is_some() {
        terminal_windows_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_LINKS_PROBE").is_some() {
        terminal_links_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_LOOK_PROBE").is_some() {
        terminal_look_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_START_PROBE").is_some() {
        terminal_start_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_MENUS_PROBE").is_some() {
        terminals::offers::probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_DRAG_PROBE").is_some() {
        terminals::moves::probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_TOLD_PROBE").is_some() {
        terminals::state::probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_TABS_PROBE").is_some() {
        terminals::list::probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_COMMANDS_PROBE").is_some() {
        terminal_commands_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TAB_STOPS_PROBE").is_some() {
        stops_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WHITESPACE_PROBE").is_some() {
        whitespace_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PAIRS_PROBE").is_some() {
        pairs_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TRACKING_PROBE").is_some() {
        tracking_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_AFTER_SUGGESTION_PROBE").is_some() {
        after_suggestion_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_BESIDE_LIST_PROBE").is_some() {
        beside_list_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COLORED_COPY_PROBE").is_some() {
        colored_copy_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COPYING_PROBE").is_some() {
        copying_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LINES_PROBE").is_some() {
        lines_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SCROLLING_PROBE").is_some() {
        scrolling_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FONTS_PROBE").is_some() {
        fonts_probe::exercise(&view, cx, &root, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_BRACKET_COLORS_PROBE").is_some() {
        brackets_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ACTION_LIST_PROBE").is_some() {
        action_list_probe::exercise(handle, &view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_OWN_FOLDS_PROBE").is_some() {
        own_folds_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_WRAP_COLUMN_PROBE").is_some() {
        wrap_column_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PLACED_CURSORS_PROBE").is_some() {
        placed_cursors_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_TEXT_PROBE").is_some() {
        search_text_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_KEPT_PROBE").is_some() {
        search_kept_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_TEXT_LARGE_PROBE").is_some() {
        search_text_large_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_HOVERS_PROBE").is_some() {
        hovers_probe::exercise(handle, &view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COLOR_PICKER_PROBE").is_some() {
        colors_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PEEK_PROBE").is_some() {
        peek_probe::exercise(&view, cx, draw, key, drag, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LAUNCHER_PROBE").is_some() {
        launcher_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DISASSEMBLY_PROBE").is_some() {
        disassembly_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MACHINE_PROBE").is_some() {
        machine_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_POINT_MARKS_PROBE").is_some() {
        point_marks_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_BREAKPOINTS_PROBE").is_some() {
        breakpoints_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_SESSION_PROBE").is_some() {
        debug_session_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_PARTS_PROBE").is_some() {
        debug_parts_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_LINES_PROBE").is_some() {
        debug_lines_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_VALUES_PROBE").is_some() {
        debug_values_probe::exercise(handle, &view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_JSON_SCHEMAS_PROBE").is_some() {
        json_schemas::exercise(&view, &root, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TYPESCRIPT_PROJECTS_PROBE").is_some() {
        typescript_projects_probe::exercise(&view, &root, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TYPESCRIPT_SETTINGS_PROBE").is_some() {
        typescript_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEXTS_PROBE").is_some() {
        texts_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CELL_TEXTS_PROBE").is_some() {
        cell_texts_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SUGGESTIONS_PROBE").is_some() {
        suggestions_probe::exercise(&view, cx, draw, key, drag, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_LOCAL_HISTORY_PROBE").is_some() {
        local_history_probe::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_RENAME_CONFLICTS_PROBE").is_some() {
        rename_conflicts::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_LONG_PROBE").is_some() {
        search_long::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_CELLS_PROBE").is_some() {
        search_cells::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_VIEW_PROBE").is_some() {
        search_view::exercise(&view, cx, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_UNDO_PROBE").is_some() {
        explorer_undo::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXPLORER_FILES_PROBE").is_some() {
        explorer_files::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_NAVIGATION_PROBE").is_some() {
        editor_navigation::exercise(&view, cx, &file, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_STICKY_PROBE").is_some() {
        sticky_probe::exercise(&view, cx, draw, key, click, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_HISTORY_PROBE").is_some() {
        history_probe::exercise(&view, &file, cx, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MINIMAP_PROBE").is_some() {
        minimap_probe::exercise(&view, cx, draw, key, click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PROBLEMS_PROBE").is_some() {
        problems_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PROBLEM_VIEWS_PROBE").is_some() {
        problem_views::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REFACTOR_PREVIEW_PROBE").is_some() {
        refactor_preview::exercise(&view, cx, &root, draw, key, modified_click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_UNDO_ALL_PROBE").is_some() {
        undo_all::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_MOVES_PROBE").is_some() {
        notebook_moves::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_UNDO_FILES_PROBE").is_some() {
        undo_files::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CLOSED_CELLS_PROBE").is_some() {
        closed_cells::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MOVED_HISTORY_PROBE").is_some() {
        moved_history::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_OUTPUT_VIEWS_PROBE").is_some() {
        output_views::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_COMMANDS_PROBE").is_some() {
        task_commands::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_LOOKS_PROBE").is_some() {
        task_looks::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_LIST_PROBE").is_some() {
        task_list::exercise(&view, &root, &file, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REPLACEMENT_PROBE").is_some() {
        replacement_probe::exercise(&view, &root, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FOLDER_TASKS_PROBE").is_some() {
        automatic_tasks_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_CONFIG_PROBE").is_some() {
        configure_task_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXCLUDES_PROBE").is_some() {
        excludes_probe::exercise(&view, &root, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SAVED_SEARCH_PROBE").is_some() {
        saved_search_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEXTMATE_PROBE").is_some() || textmate_probe::builtin() {
        textmate_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COMMENTS_VIEW_PROBE").is_some() {
        comments_view_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COVERAGE_VIEW_PROBE").is_some() {
        coverage_view_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_RELATED_TESTS_PROBE").is_some() {
        related_tests_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_COMMANDS_PROBE").is_some() {
        test_commands_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_MARKS_PROBE").is_some() {
        test_marks_probe::exercise(handle, &view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_NOTES_PROBE").is_some() {
        test_notes_probe::exercise(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_VIEW_PROBE").is_some() {
        test_view_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_RESULTS_PROBE").is_some() {
        test_results_probe::exercise(&view, cx, &root, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_COVERAGE_PROBE").is_some() {
        coverage_probe::exercise(&view, &file, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_EDITOR_OPTIONS_PROBE").is_some() {
        search_editor_options_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SNIPPET_FILES_PROBE").is_some() {
        snippet_files_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SEARCH_EDITOR_PROBE").is_some() {
        search_editor_probe::exercise(&view, cx, &root, draw, key, click_count).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_TERMINAL_PROBE").is_some() {
        debug_terminal_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_BROWSER_PROBE").is_some() {
        browser_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_TAB_PROBE").is_some() {
        browser_tab_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(drawn_pages)]
    if std::env::var_os("CODE_GPUI_DRAWN_TABS_PROBE").is_some() {
        drawn_tabs_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_DEVICE_PROBE").is_some() {
        browser_device_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_RESTART_PROBE").is_some() {
        browser_restart_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("CODE_GPUI_BROWSER_SITE_PROBE").is_some() {
        browser_site_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_INSET_PROBE").is_some() {
        inset_probe::exercise(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PORTS_PROBE").is_some() {
        ports_probe::exercise(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDIT_SEQUENCE_PROBE").is_some() {
        edit_sequence_probe::exercise(&view, key, cx).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EXTENSION_RUNTIME_PROBE").is_some() {
        let id = "gpui.untitled-test";
        wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(id));
        view.read_with(cx, |app, _| {
            assert!(!app.extension_runtime.contains_key(id));
            app.send(json!({"type":"command","id":"test.untitled","args":["create",{}]}));
        });
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .extension_runtime
            .get(id)
            .is_some_and(|r| r.status == "Active"
                && r.total.is_some()
                && r.event.as_deref() == Some("onCommand:test.untitled")));
        let command = |cx: &mut gpui::AsyncApp, command| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(command), w, cx))
                .unwrap();
        };
        command(cx, developer::running::OPEN);
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            let mut running = app.developer.running.list.iter();
            app.tabs[app.active].title() == "Running Extensions"
                && running.any(|ext| ext.id == id && ext.busy().is_some())
        });
        command(cx, "perfview.show");
        wait_until!(
            view,
            cx,
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Virtual(doc)) if doc.text.contains("code/extHost/ready") && doc.text.contains(id))
        );
        println!(
            "Verified extension activation, the running extensions page and host startup timings."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_UNTITLED_PROBE").is_some() {
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .is_loaded("gpui.untitled-test"));
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.untitled","args":["smoke"]}));
        });
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains("Draft shown")));
        let path = root.join("saved-draft.js");
        let count = view.read_with(cx, |app, _| app.tabs.len());
        for (destination, result) in [
            (None, "Draft cancelled"),
            (Some(path.clone()), "Draft saved"),
        ] {
            view.update(cx, |app, _| {
                let Tab::Virtual(doc) = &app.tabs[app.active] else {
                    panic!("No draft")
                };
                assert!(doc.dirty() && doc.crlf && doc.writable);
                assert_eq!(doc.language, "javascript");
                assert_eq!(doc.text.as_ref(), "draft 😀\nnext!");
                app.saves.destinations.push_back(destination);
                app.send(json!({"type":"command","id":"test.untitled","args":["smokeSave"]}));
            });
            wait_until!(view, cx, |app: &Workbench, _: &App| app
                .output
                .iter()
                .any(|s| s.contains(result)));
        }
        view.read_with(cx, |app, _| {
            assert_eq!(app.tabs.len(), count);
            assert_eq!(app.index(&path), Some(app.active));
            assert!(!app.tabs[app.active].dirty());
        });
        let expected: Vec<_> = "\u{feff}draft 😀\r\nnext!"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(fs::read(&path).unwrap(), expected);
        println!(
            "Verified extension-created drafts, background edits, editor edits, cancellation and UTF-16 Save As."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SYNTAX_TOKENS_PROBE").is_some() {
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .is_loaded("gpui.syntax-tokens"));
        view.read_with(cx, |app, _| app.execute("test.syntax.smoke"));
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains("Syntax OK") || s.contains("Syntax failed")));
        view.read_with(cx, |app, _| {
            assert!(
                app.output.iter().any(|s| s.contains("Syntax OK 2,1,3")),
                "{:?}",
                app.output
            )
        });
        println!(
            "Verified extension syntax highlighting, color map and UTF-16 string, comment and regex tokens."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LOCALIZATION_PROBE").is_some() {
        wait_until!(view, cx, |a: &Workbench, cx: &App| a
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == "gpui.localization.inspect"
                && cmd.title == "Exemple: Inspecter"));
        key(cx, "cmd-shift-p");
        for ch in ["e", "x", "e", "m", "p", "l", "e"] {
            key(cx, ch);
        }
        wait_until!(view, cx, |a: &Workbench, _: &App| a
            .choices
            .first()
            .is_some_and(|item| item.title == "Exemple: Inspecter"));
        draw(cx, "localized-command");
        key(cx, "enter");
        wait_until!(view, cx, |a: &Workbench, _: &App| a.output.iter().any(
            |s| s.contains("Bienvenue, Ada !")
                && s.contains("Enregistrer")
                && s.contains("Ouvrir café.txt")
        ));
        println!(
            "Verified localized command discovery, activation and translated runtime messages."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_CUSTOM_NAVIGATION_PROBE").is_some() {
        custom_navigation_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_AUTO_INDENT_PROBE").is_some() {
        auto_indent_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TYPING_PROBE").is_some() {
        typing_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SAVING_PROBE").is_some() {
        saving_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_FRAME_PROBE").is_some() {
        frame_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_APP_ZOOM_PROBE").is_some() {
        app_zoom_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PLACES_PROBE").is_some() {
        places_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TABS_PROBE").is_some() {
        tabs_probe::run(&view, cx, &root, draw, key, drag_with).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_COMMANDS_PROBE").is_some() {
        editor_commands_probe::run(&view, cx, &file, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_MULTI_HIGHLIGHT_PROBE").is_some() {
        multi_highlight_probe::run(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_PANEL_ICON_PROBE").is_some() {
        panel_icon_probe::run(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_REVIEW_COMMENTS_PROBE").is_some() {
        review_comments_probe::run(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GUIDES_PROBE").is_some() {
        guides_probe::run(&view, cx, draw).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_ZEN_PROBE").is_some() {
        zen_probe::run(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SECONDARY_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| a
            .secondary
            .views
            .iter()
            .any(|v| v.view_id == "test.secondary"));
        let hide_view = |cx: &mut gpui::AsyncApp, hide: bool| {
            view.read_with(cx, |a, _| {
                a.send(
                    json!({"type":"command","id":"test.hideSidebar","args":["test.disabled",hide]}),
                )
            });
        };
        hide_view(cx, true);
        wait_for!(|a: &Workbench, _: &App| a.secondary.views.is_empty());
        key(cx, "cmd-alt-b");
        draw(cx, "secondary-empty");
        view.read_with(cx, |a, _| {
            assert!(a.secondary.visible && a.secondary.selected.is_none());
        });
        // A newly enabled contribution should populate the already open bar.
        hide_view(cx, false);
        wait_for!(|a: &Workbench, _: &App| a.secondary.visible
            && a.secondary.selected.as_deref() == Some("test.secondary")
            && a.secondary_pane().is_some());
        draw(cx, "secondary-contributed");
        wait_for!(|a: &Workbench, _: &App| a
            .output
            .iter()
            .any(|line| line.contains("Secondary view connected")));
        let id = view
            .downgrade()
            .update_in(cx, |a, w, cx| {
                let pane = a.secondary_pane().unwrap();
                assert!(pane.panel.focus_handle(cx).is_focused(w));
                pane.id.clone()
            })
            .unwrap();
        key(cx, "cmd-alt-b");
        wait_for!(|a: &Workbench, _: &App| !a.secondary.visible
            && a.output
                .iter()
                .any(|line| line.contains("Secondary visible false")));
        key(cx, "cmd-alt-b");
        wait_for!(|a: &Workbench, _: &App| a.secondary.visible
            && a.secondary_pane().is_some_and(|p| p.id == id));
        key(cx, "cmd-alt-b");
        wait_for!(|a: &Workbench, _: &App| !a.secondary.visible);
        let editor = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                let focus = app.tabs[app.active].editor().unwrap().focus_handle(cx);
                w.focus(&focus, cx);
                app.send(json!({"type":"command","id":"test.showSecondary","args":[true]}));
                focus
            })
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| a.secondary.visible
            && a.secondary_pane().is_some_and(|p| p.id == id));
        draw(cx, "secondary-preserve-focus");
        handle
            .update(cx, |_, w, _| assert!(editor.is_focused(w)))
            .unwrap();
        println!(
            "Verified secondary webview messaging, retained reveal and preservation of editor focus."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LAYOUT_PROBE").is_some() {
        layout_probe::run(&view, cx, draw, key, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SPLIT_EDITOR_PROBE").is_some() {
        layout_probe::split_editor(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SELECTION_SOURCE_PROBE").is_some() {
        layout_probe::selection_source(&view, cx, draw, key, click, drag).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CURSOR_MOTION_PROBE").is_some() {
        layout_probe::cursor_motion(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_VISIBLE_RANGES_PROBE").is_some() {
        layout_probe::visible_ranges(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_VIEWPORT_PROBE").is_some() {
        layout_probe::diff_viewport(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_DIFF_DOCUMENT_PROBE").is_some() {
        layout_probe::diff_document(&view, cx, &root, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_COPY_EDITOR_PROBE").is_some() {
        layout_probe::copy_editor(&view, cx, draw, key, drag_with).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_RECENT_CLOSE_PROBE").is_some() {
        layout_probe::recent_close(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_TAB_MOVE_PROBE").is_some() {
        layout_probe::tab_moves(&view, cx, draw, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_GROUP_NAV_PROBE").is_some() {
        layout_probe::navigation(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_SIZING_PROBE").is_some() {
        layout_probe::sizing(&view, cx, draw, key, click).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CENTERED_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| a.is_loaded("gpui-test.editor-options"));
        let command = |cx: &mut gpui::AsyncApp, id| {
            view.downgrade()
                .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
                .unwrap();
        };
        let editor = view.read_with(cx, |a, _| a.tabs[a.active].editor().unwrap().clone());
        let bounds = |cx: &mut gpui::AsyncApp, id: &str| {
            draw(cx, "");
            draw(cx, id);
            let b = editor.read_with(cx, |s, _| s.input_bounds());
            (f32::from(b.left()), f32::from(b.right()))
        };
        let check =
            |v: f32, target: f32| assert!((v - target).abs() < 1.5, "{v} expected {target}");
        let (left, right) = bounds(cx, "");
        let panel = view
            .downgrade()
            .update_in(cx, |a, w, _| a.panel_layout(w))
            .unwrap();
        let [origin, top] = panel.origin;
        let [width, height] = panel.editor;
        let y = top + height / 2.;
        let initial =
            centered::State::default().layout(width, groups::Layout::Leaf.minimum()[0], false);
        view.read_with(cx, |a, _| {
            a.send(json!({"type":"command","id":"test.options","args":[null,centered::TOGGLE]}))
        });
        wait_for!(|a: &Workbench, _: &App| a.centered.enabled);
        view.update(cx, |a, cx| {
            a.toast = None;
            cx.notify()
        });
        let start = bounds(cx, "centered");
        check(start.0 - left, initial.left);
        check(right - start.1, initial.right);
        // Input bounds exclude padding and the minimap. Their offset from
        // the uncentered editor locates the actual sash within the frame.
        let left_sash = origin + (start.0 - left);
        drag(cx, left_sash, y, left_sash + 30., y);
        let moved = bounds(cx, "centered-drag");
        check(moved.0 - start.0, 30.);
        check(start.1 - moved.1, 30.);
        // The drag helper first moves 8px normally, then switches to Alt.
        let right_sash = origin + width - (right - moved.1);
        drag_with(
            cx,
            right_sash,
            y,
            right_sash + 33.,
            y,
            gpui::Modifiers {
                alt: true,
                ..Default::default()
            },
        );
        let asym = bounds(cx, "centered-asymmetric");
        check(asym.0 - moved.0, -8.);
        check(asym.1 - moved.1, 33.);
        command(cx, centered::TOGGLE);
        check(bounds(cx, "").0, left);
        command(cx, centered::TOGGLE);
        check(bounds(cx, "").0, asym.0);
        click_count(cx, right_sash + 33., y, 2);
        check(bounds(cx, "").0, start.0);
        view.update(cx, |a, cx| {
            a.set_preference(
                true,
                "workbench.editor.centeredLayoutFixedWidth",
                json!(true),
                cx,
            )
        });
        let fixed = bounds(cx, "centered-fixed");
        check(fixed.0 - left, 60.);
        check(right - fixed.1, 60.);
        view.update(cx, |a, cx| {
            a.set_preference(
                true,
                "workbench.editor.centeredLayoutFixedWidth",
                json!(false),
                cx,
            )
        });
        command(cx, "new");
        command(cx, "workbench.action.moveEditorToRightGroup");
        let columns = bounds(cx, "centered-columns");
        check(columns.0, left);
        // Compare input edges, which exclude the editor padding.
        check(columns.1, right - width / 2.);
        command(cx, "group.toggleLayout");
        check(bounds(cx, "centered-stacked").0, start.0);
        command(cx, "group.toggleLayout");
        view.update(cx, |a, cx| {
            a.set_preference(
                true,
                "workbench.editor.centeredLayoutAutoResize",
                json!(false),
                cx,
            )
        });
        check(bounds(cx, "centered-split").0, start.0);
        let divider = left_sash + initial.editor / 2.;
        drag(cx, divider, y, divider - 30., y);
        view.read_with(cx, |a, _| {
            check(
                a.groups.layout.root().1 * initial.editor,
                initial.editor / 2. - 30.,
            )
        });
        command(cx, "group.first");
        command(cx, "group.join");
        command(cx, centered::TOGGLE);
        let restored = bounds(cx, "centered-off");
        check(restored.0, left);
        check(restored.1, right);
        println!(
            "Verified centered layout via extension, both sashes, Alt drag, reset, fixed width, auto-resize and nested split coordinates."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_INDENT_GUIDES_PROBE").is_some() {
        guides_probe::indentation(&view, cx, draw);
        return;
    }
    if std::env::var_os("CODE_GPUI_TYPOGRAPHY_PROBE").is_some() {
        typography_probe::run(&view, cx, draw, click, key).await;
        return;
    }
    if std::env::var_os("CODE_GPUI_CHANGELOG_PROBE").is_some() {
        use details::{Changelog, PageState, Section};
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                a.sidebar_width = 252.;
                a.preview_local("code-gpui.workbench-extension", w, cx)
            })
            .unwrap();
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active],Tab::Extension(page)
            if matches!(page.state,PageState::Ready{changelog:Changelog::Unloaded,..}))
        );
        click_extension(cx, "Changelog");
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active],Tab::Extension(page)
            if page.section==Section::Changelog && matches!(page.state,PageState::Ready{changelog:Changelog::Ready{..},..}))
        );
        draw(cx, "");
        wait_for!(
            |a: &Workbench, cx: &App| matches!(&a.tabs[a.active],Tab::Extension(page)
            if matches!(&page.state,PageState::Ready{changelog:Changelog::Ready{body,images},..}
                if images.len()==1 && body.read(cx).rendered_text().as_str().contains("Release history")))
        );
        draw(cx, "extension-changelog");
        let cached = |a: &Workbench| match &a.tabs[a.active] {
            Tab::Extension(page) => match &page.state {
                PageState::Ready {
                    changelog: Changelog::Ready { body, .. },
                    ..
                } => Some(body.entity_id()),
                _ => None,
            },
            _ => None,
        };
        let before = view.read_with(cx, |a, _| cached(a));
        click_extension(cx, "Details");
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active],Tab::Extension(page) if page.section==Section::Details)
        );
        click_extension(cx, "Changelog");
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active],Tab::Extension(page) if page.section==Section::Changelog && cached(a)==before)
        );
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                a.preview_local("code-gpui.paper-theme", w, cx);
                a.extension_section(Section::Changelog, w, cx);
            })
            .unwrap();
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active],Tab::Extension(page)
            if page.section==Section::Changelog && matches!(&page.state,PageState::Ready{changelog:Changelog::Missing,..}))
        );
        draw(cx, "extension-changelog-missing");
        key(cx, "cmd-w");
        wait_for!(|a: &Workbench, _: &App| a.active_path() == Some(file.as_path()));
        println!(
            "Verified lazy VSIX changelog, local image, cached sections and empty changelog after switching to a directory."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_ENCODING_TOOLS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let money = root.join("money.txt");
        let japan = root.join("japan.js");
        let command = |cx: &mut gpui::AsyncApp, options: Value| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command", "id":"test.encodingTools", "args":[options]}))
            });
        };
        command(
            cx,
            json!({"operation":"diff", "paths":[money, japan], "checkRejection":true}),
        );
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(d, _)) if d.title == "Encoded files")
        );
        view.read_with(cx, |app, _| {
            assert!(app.index(&money).is_none());
            // The editor inside has the encoding of the comparison.
            let own = app.index(&japan).unwrap();
            let doc = app.tabs[own].doc().unwrap();
            assert!(app.groups.is_inner(own) && doc.text.as_ref() == "東京 x\n");
            assert_eq!(doc.format().id(), "shiftjis");
        });
        draw(cx, "encoded-diff");
        key(cx, "cmd-w");
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(file.as_path()));
        key(cx, "cmd-shift-h");
        wait_for!(|app: &Workbench, _: &App| app.search.replacing);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.search
                    .query
                    .update(cx, |q, cx| q.set_value("café", w, cx));
                app.search
                    .replacement
                    .update(cx, |q, cx| q.set_value("thé", w, cx));
                app.run_search(cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.search.matches.len() == 1);
        draw(cx, "encoded-search");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert_eq!(app.search.matches[0].path, money);
                app.apply_matches(None, w, cx);
            })
            .unwrap();
        let dirty = |app: &Workbench, path: &Path, id: &str, text: &str| {
            app.index(path)
                .and_then(|ix| app.tabs[ix].doc())
                .is_some_and(|doc| {
                    doc.text.as_ref() == text && doc.format().id() == id && doc.crlf && doc.dirty()
                })
        };
        // Replacing saves the file as it was encoded, without a tab for it.
        wait_for!(|app: &Workbench, _: &App| !app.search.applying && app.search.matches.is_empty());
        assert_eq!(fs::read(&money).unwrap(), b"\x80 th\xe9\r\n");
        assert!(view.read_with(cx, |app, _| app.index(&money).is_none()));
        command(
            cx,
            json!({"pattern":"東京", "include":"**/japan.js", "end":2, "replacement":"日本"}),
        );
        wait_for!(|app: &Workbench, _: &App| dirty(app, &japan, "shiftjis", "日本 x\n"));
        assert_eq!(fs::read(&japan).unwrap(), b"\x93\x8c\x8b\x9e x\r\n");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.activate(app.index(&japan).unwrap(), w, cx);
            })
            .unwrap();
        key(cx, "cmd-s");
        wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
        assert_eq!(fs::read(&japan).unwrap(), b"\x93\xfa\x96\x7b x\r\n");
        println!(
            "Verified encoded diffs, native replacement and extension search and edits with byte-exact saves."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_ENCODING_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let menu = |cx: &mut gpui::AsyncApp| {
            draw(cx, "");
            let bounds = view.read_with(cx, |app, _| app.encoding_bounds.unwrap().center());
            click(cx, bounds.x.into(), bounds.y.into());
        };
        let choose = |cx: &mut gpui::AsyncApp, label: &str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    assert!(matches!(app.picker, Some(Picker::Encoding(_))));
                    let ix = app.choices.iter().position(|c| c.title == label).unwrap();
                    app.choose(ix, w, cx);
                })
                .unwrap();
        };
        let check = |app: &Workbench, id: &str, text: &str| {
            let doc = app.tabs[app.active].doc().unwrap();
            doc.path.as_ref() == Some(&file)
                && doc.format().id() == id
                && doc.text.as_ref() == text
                && doc.crlf
                && !doc.dirty()
        };
        menu(cx);
        choose(cx, "Reopen with Encoding");
        draw(cx, "editor-encoding");
        choose(cx, "Western (Windows 1252)");
        assert!(view.read_with(cx, |app, _| check(app, "windows1252", "cafÃ©\n")));
        menu(cx);
        choose(cx, "Reopen with Encoding");
        choose(cx, "UTF-8");
        assert!(view.read_with(cx, |app, _| check(app, "utf8", "café\n")));
        menu(cx);
        choose(cx, "Save with Encoding");
        choose(cx, "UTF-8 with BOM");
        wait_for!(|app: &Workbench, _: &App| check(app, "utf8bom", "café\n"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "\u{feff}café\r\n");
        let legacy = root.join("western.txt");
        fs::write(&legacy, [0x80]).unwrap();
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.eol","args":["encoded",legacy]}))
        });
        wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Encoding(_))));
        choose(cx, "Save with Encoding");
        choose(cx, "Western (Windows 1252)");
        wait_for!(|app: &Workbench, _: &App| check(app, "windows1252", "café\n"));
        assert_eq!(fs::read(&file).unwrap(), b"caf\xe9\r\n");
        key(cx, "z");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
        menu(cx);
        choose(cx, "Reopen with Encoding");
        choose(cx, "UTF-8");
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(doc.text.contains('z') && doc.dirty() && doc.format().id() == "windows1252");
            let background = app.tabs[app.index(&legacy).unwrap()].doc().unwrap();
            assert!(background.text.as_ref() == "€" && background.format().id() == "windows1252");
        });
        // The host guesses the encoding of a file that opens.
        let russian = "Это простой текст на русском языке. Он достаточно длинный. ".repeat(4);
        let bytes = russian.chars().map(|ch| match u32::from(ch) {
            code @ ..0x80 => code as u8,
            code => (code - 0x410 + 0xc0) as u8,
        });
        let path = root.join("russian.txt");
        fs::write(&path, bytes.collect::<Vec<_>>()).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.write_preference(false, "files.autoGuessEncoding", json!(true), cx)
                    .unwrap();
                app.open_file(&path, None, w, cx);
            })
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().is_some_and(|doc| {
                doc.path.as_ref() == Some(&path)
                    && doc.text.as_ref() == russian
                    && doc.format().short() == "Windows 1251"
                    && !doc.dirty()
            })
        );
        draw(cx, "editor-encoding-guessed");
        println!(
            "Verified encoding picker, legacy and BOM saves, clean reopen, dirty protection and real extension background decoding."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_EOL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        draw(cx, "");
        let bounds = view.read_with(cx, |app, _| app.eol_bounds.unwrap().center());
        click(cx, bounds.x.into(), bounds.y.into());
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Eol(_)))
                && app.selected == 0
        );
        draw(cx, "editor-eol");
        key(cx, "down");
        key(cx, "enter");
        let check = |app: &Workbench, crlf, dirty| {
            let doc = app.tabs[app.active].doc().unwrap();
            doc.crlf == crlf && doc.dirty() == dirty && doc.text.as_ref() == "first 😀\nnext\n"
        };
        wait_for!(|app: &Workbench, _: &App| check(app, true, true));
        key(cx, "z");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .unwrap()
            .text
            .contains('z'));
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| check(app, true, true));
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| check(app, false, false));
        key(cx, "cmd-shift-z");
        wait_for!(|app: &Workbench, _: &App| check(app, true, true));
        key(cx, "cmd-s");
        wait_for!(|app: &Workbench, _: &App| check(app, true, false));
        assert_eq!(fs::read_to_string(&file).unwrap(), "first 😀\r\nnext\r\n");
        let ask = |cx: &mut gpui::AsyncApp, args: Value| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":"test.eol","args":args}))
            });
        };
        ask(cx, json!(["workspace", 1]));
        wait_for!(|app: &Workbench, _: &App| check(app, false, true));
        let copy = root.join("kept-lf.txt");
        fs::write(&file, "external").unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.save(app.active, None, w, cx).is_err());
                app.save(app.active, Some(copy.clone()), w, cx).unwrap();
                assert_eq!(fs::read_to_string(&copy).unwrap(), "first 😀\nnext\n");
                assert_eq!(fs::read_to_string(&file).unwrap(), "external");
                fs::write(&copy, "first 😀\r\nnext\r\n").unwrap();
                app.revert(w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| check(app, true, false));
        let single = root.join("one-line.txt");
        fs::write(&single, "x").unwrap();
        let target = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&single, None, w, cx));
                !app.tabs[app.active].doc().unwrap().crlf
            })
            .unwrap();
        ask(cx, json!(["editor", if target { 2 } else { 1 }]));
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|d| d.dirty() && d.crlf == target && d.text.as_ref() == "x"));
        ask(cx, json!(["insert", "\ny"]));
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|d| d.dirty() && d.crlf == target && d.text.as_ref() == "x\ny"));
        key(cx, "cmd-s");
        wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
        assert_eq!(
            fs::read_to_string(&single).unwrap(),
            if target { "x\r\ny" } else { "x\ny" }
        );
        ask(cx, json!(["editor", if target { 1 } else { 2 }, "\nz"]));
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|d| d.crlf != target && d.dirty() && d.text.as_ref() == "x\ny\nz"));
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|d| d.crlf == target && !d.dirty() && d.text.as_ref() == "x\ny"));
        println!(
            "Verified the EOL indicator, undo, redo, save, external conflict, Save As, reload and single-line extension edits."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_INDENT_PROBE").is_some() {
        let path = root.join("spaces.txt");
        let original = "sample\n  😀example\n    nested\n  end\n";
        fs::write(&path, original).unwrap();
        let command = |cx: &mut gpui::AsyncApp, id| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                .unwrap()
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(
                    &path,
                    Some(Pos {
                        line: 1,
                        character: 4,
                    }),
                    w,
                    cx,
                );
                let doc = app.tabs[app.active].doc().unwrap();
                assert_eq!(doc.indent.tab_size, 2);
                assert!(doc.indent.insert_spaces);
            })
            .unwrap();
        command(cx, "indentation");
        draw(cx, "indentation-picker");
        key(cx, "down");
        key(cx, "enter");
        draw(cx, "tab-width");
        key(cx, "enter");
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(!doc.indent.insert_spaces && doc.indent.tab_size == 2 && !doc.dirty());
        });
        command(cx, "editor.action.indentationToTabs");
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(
                doc.text.as_ref(),
                "sample\n\t😀example\n\t\tnested\n\tend\n"
            );
            assert_eq!(
                doc.current_selection(cx).1,
                Pos {
                    line: 1,
                    character: 3
                }
            );
        });
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
        command(cx, "editor.action.detectIndentation");
        view.read_with(cx, |app, _| {
            assert!(app.tabs[app.active].doc().unwrap().indent.insert_spaces)
        });
        key(cx, "tab");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
        view.read_with(cx, |app, _| {
            let text = &app.tabs[app.active].doc().unwrap().text;
            assert!(text.len() == original.len() + 2 && !text.contains('\t'));
        });
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        println!(
            "Verified file indentation, picker changes, Unicode caret, conversion, undo and Tab insertion."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_BLAME_PROBE").is_some() {
        let editor = view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().editor.entity_id()
        });
        let shown = |app: &Workbench, expected: &str| {
            app.layers.shown_inlays.get(&editor).is_some_and(|hints|
                hints.iter().any(|hint| hint.position == lsp_types::Position::new(0, 7)
                    && matches!(&hint.label, lsp_types::InlayHintLabel::String(label) if label.contains(expected))))
        };
        macro_rules! wait_blame {
            ($condition:expr) => {{
                for _ in 0..120 {
                    draw(cx, "");
                    if view.read_with(cx, $condition) {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(40))
                        .await;
                }
                assert!(view.read_with(cx, $condition), "{}", stringify!($condition));
            }};
        }
        wait_blame!(|app: &Workbench, _: &App| app
            .blame
            .status
            .as_deref()
            .is_some_and(|s| s.starts_with("Fixture ("))
            && app.blame.inline.is_none());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.set_preference(true, "git.blame.editorDecoration.enabled", json!(false), cx);
                app.command(&Cmd("git.blame.toggleEditorDecoration"), w, cx);
            })
            .unwrap();
        wait_blame!(|app: &Workbench, _: &App| shown(app, "Create notes, Fixture"));
        draw(cx, "git-blame");
        // An index-only change must update attribution without a caret move.
        source_control::Repository::blame_fixture_index(&root, false);
        wait_blame!(|app: &Workbench, _: &App| app.blame.status.is_none());
        source_control::Repository::blame_fixture_index(&root, true);
        wait_blame!(|app: &Workbench, _: &App| app.blame.committed());
        key(cx, "x");
        wait_blame!(|app: &Workbench, _: &App| app.blame.status.as_deref()
            == Some("Not Committed Yet")
            && !app.blame.committed());
        key(cx, "cmd-z");
        wait_blame!(
            |app: &Workbench, _: &App| app.blame.committed() && shown(app, "Create notes, Fixture")
        );
        draw(cx, "");
        let bounds = view.read_with(cx, |app, _| app.blame.bounds.unwrap().center());
        click(cx, bounds.x.into(), bounds.y.into());
        wait_blame!(
            |app: &Workbench, _: &App| app.active_multi_diff().is_some_and(|page| {
                let shown = page.cursor().map(|(name, _)| name);
                page.title().contains(" - ") && shown.as_deref() == Some("before.txt")
            }) && app.blame.status.is_none()
        );
        draw(cx, "git-blame-diff");
        println!(
            "Verified Git blame at a Unicode line end, edits, undo and clicking through a rename to the original commit."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TIMELINE_MENUS_PROBE").is_some() {
        let locate = |app: &Workbench, label: &str| {
            app.timeline
                .rows
                .iter()
                .enumerate()
                .find_map(|(i, row)| match row {
                    timeline::Row::Provider(item) if item.label == label => Some((i, item.key)),
                    _ => None,
                })
        };
        // The view starts closed.
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("timeline.focus"), w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.timeline.loading()
            && locate(app, "Saved four").is_some());
        draw(cx, "");
        let [(a, one), (b, two), (_, note)] = view.read_with(cx, |app, _| {
            ["Saved one", "Saved two", "Saved three"].map(|label| locate(app, label).unwrap())
        });
        wait_for!(|app: &Workbench, _: &App| app
            .timeline
            .actions(Some(note), app.sidebar_width)
            .is_some_and(|actions| !actions.context.is_empty()));
        let button = |cx: &mut gpui::AsyncApp, id: u64, command: &str| {
            let point = view.read_with(cx, |app, _| {
                app.timeline.action_points[&format!("{id}:{command}")]
            });
            click(cx, point.x.into(), point.y.into());
        };
        draw(cx, "timeline-actions");
        button(cx, 0, "clock.title");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["title",true,"file",false]"#)));
        let list = view.read_with(cx, |app, _| app.timeline.bounds[1]);
        let row_y = |i: usize| f32::from(list.top()) + i as f32 * 22. + 11.;
        modified_click(
            cx,
            f32::from(list.left()) + 40.,
            row_y(a),
            1,
            gpui::Modifiers {
                platform: cfg!(target_os = "macos"),
                control: !cfg!(target_os = "macos"),
                ..Default::default()
            },
        );
        wait_for!(|app: &Workbench, _: &App| app
            .timeline
            .menus
            .as_ref()
            .is_some_and(|m| m.selection == [Some(one)]));
        draw(cx, "timeline-actions-single");
        button(cx, one, "clock.inspect");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["inspect","one",true,true,"clock","file","single","#)));
        let single = view.read_with(cx, |app, _| {
            let actions = app.timeline.actions(Some(one), app.sidebar_width).unwrap();
            assert!(!actions.context.is_empty());
            actions.command("clock.single")
        });
        // Dispatch the same action as the native popup without blocking
        // the test window on an OS menu.
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_action(Box::new(single.clone()), cx)
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["single","one",true,true,"clock","#)));
        modified_click(
            cx,
            f32::from(list.left()) + 40.,
            row_y(b),
            1,
            gpui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        wait_for!(|app: &Workbench, _: &App| app
            .timeline
            .menus
            .as_ref()
            .is_some_and(|m| m.selection == [Some(one), Some(two)]));
        draw(cx, "timeline-actions-pair");
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(single), cx))
            .unwrap();
        button(cx, two, "clock.selection");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["selection","two",true,true,"clock","file",["one","two"]"#)));
        view.read_with(cx, |app, _| {
            assert!(!app.output.iter().any(|s| s.contains("opened row")));
            assert_eq!(
                app.output
                    .iter()
                    .filter(|s| s.contains(r#"["single","one""#))
                    .count(),
                1
            );
        });
        println!(
            "Verified Timeline title, inline and popup actions, range selection, original API items and stale command guards."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TIMELINE_PROBE").is_some() {
        let first = |app: &Workbench, label: &str| {
            !app.timeline.loading()
                && matches!(app.timeline.rows.first(),
                Some(timeline::Row::Provider(item)) if item.label.starts_with(label))
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(!app.section_open(explorer::sections::Section::Timeline));
                app.settings.user["timeline.pageOnScroll"] = json!(false);
                app.command(&Cmd("timeline.focus"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| first(app, "Saved notes.txt") && app.timeline.more());
        draw(cx, "explorer-timeline");
        let bounds = view.read_with(cx, |app, _| app.timeline.bounds.clone());
        assert_eq!(bounds.len(), 3);
        let row = bounds[1];
        click(cx, row.center().x.into(), f32::from(row.top()) + 11.);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"[true,true,true,"Saved notes.txt"#)));
        let more = bounds[2].center();
        click(cx, more.x.into(), more.y.into());
        wait_for!(|app: &Workbench, _: &App| !app.timeline.more() && app.timeline.rows.len() == 4);
        draw(cx, "explorer-timeline-older");
        let list = view.read_with(cx, |app, _| app.timeline.bounds[1]);
        click(cx, list.center().x.into(), f32::from(list.bottom()) - 33.);
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(editor,_))
            if editor.timeline_path.as_ref() == Some(&file)
            && editor.original.contains("/before.txt?")
            && editor.modified.contains("/notes.txt?"))
        );
        draw(cx, "explorer-timeline-git");
        let title = view.read_with(cx, |app, _| app.timeline.bounds[0]);
        click(cx, f32::from(title.left()) + 12., title.center().y.into());
        view.read_with(cx, |app, _| {
            assert!(
                app.sections
                    .collapsed(explorer::sections::Section::Timeline)
            )
        });
        let command = |cx: &mut gpui::AsyncApp, id| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                .unwrap();
        };
        command(cx, "timeline.refresh");
        wait_for!(|app: &Workbench, _: &App| first(app, "Saved notes.txt")
            && app.timeline.more()
            && !app
                .sections
                .collapsed(explorer::sections::Section::Timeline));
        // Leave out one source after the other, until none is left.
        let toggle = |cx: &mut gpui::AsyncApp, id: &str| {
            let action = timeline::sources::ToggleSource(id.into());
            view.downgrade()
                .update_in(cx, |app, w, cx| app.toggle_source(&action, w, cx))
                .unwrap();
        };
        let ids = view.read_with(cx, |app, _| {
            let sources = app.timeline_sources().into_iter();
            sources.map(|(id, _)| id).collect::<Vec<_>>()
        });
        assert!(ids.len() > 1);
        let (own, others): (Vec<_>, Vec<_>) = ids.iter().partition(|id| *id == "git-history");
        others.iter().for_each(|id| toggle(cx, id));
        wait_for!(|app: &Workbench, _: &App| !app.timeline.loading()
            && !app.timeline.rows.is_empty()
            && !(app.timeline.rows.iter()).any(|row| matches!(row, timeline::Row::Provider(_))));
        draw(cx, "explorer-timeline-git-only");
        own.iter().for_each(|id| toggle(cx, id));
        wait_for!(|app: &Workbench, _: &App| app
            .timeline_message()
            .starts_with("All timeline sources have been filtered out."));
        draw(cx, "explorer-timeline-nothing");
        ids.iter().for_each(|id| toggle(cx, id));
        wait_for!(|app: &Workbench, _: &App| first(app, "Saved notes.txt") && app.timeline.more());
        // Older rows come by themselves once the last one shows.
        view.update(cx, |app, cx| {
            app.settings.user["timeline.pageOnScroll"] = json!(true);
            app.refresh_timeline(false, cx);
        });
        wait_for!(|app: &Workbench, _: &App| {
            first(app, "Saved notes.txt") && !app.timeline.more() && app.timeline.rows.len() == 4
        });
        command(cx, "timeline.toggleFollowActiveEditor");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&root.join("Cargo.toml"), None, w, cx);
            })
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| {
            assert!(app.timeline.pinned() && first(app, "Saved notes.txt"))
        });
        command(cx, "timeline.toggleFollowActiveEditor");
        wait_for!(|app: &Workbench, _: &App| first(app, "Saved Cargo.toml"));
        command(cx, "timeline.showWorkspaceTimeline");
        wait_for!(|app: &Workbench, _: &App| first(app, "Whole workspace"));
        draw(cx, "explorer-timeline-workspace");
        println!(
            "Verified Explorer Timeline, item commands, Git rename diffs, paging, collapse, refresh, a choice of sources, pinning, editor changes and workspace providers."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LANGUAGE_STATUS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.language-status-test"));
        view.read_with(cx, |app, _| app.execute("languageState.start"));
        wait_for!(|app: &Workbench, _: &App| app.language_told().items.len() == 2);
        draw(cx, "");
        let open = |cx: &mut gpui::AsyncApp| {
            let p = view.read_with(cx, |app, _| app.language_told().indicator.unwrap());
            click(cx, p.x.into(), p.y.into());
            draw(cx, "");
            view.read_with(cx, |app, _| assert!(app.language_status.anchor.is_some()));
        };
        open(cx);
        key(cx, "escape");
        view.read_with(cx, |app, _| assert!(app.language_status.anchor.is_none()));
        open(cx);
        draw(cx, "language-status");
        let rows = view.read_with(cx, |app, _| app.language_status.first_row.clone());
        let first = rows[0];
        click(cx, f32::from(first.right()) - 10., first.center().y.into());
        view.read_with(cx, |app, _| {
            assert!(
                app.language_status
                    .pinned
                    .contains(&app.language_told().items[0].id)
            )
        });
        draw(cx, "language-status-pinned");
        let action = rows.last().unwrap();
        click(cx, f32::from(action.left()) + 10., action.center().y.into());
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["rebuild",true]"#)));
        view.read_with(cx, |app, _| assert!(app.language_status.anchor.is_none()));

        // Every window tells about its own editor.
        let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                .unwrap();
            draw(cx, "");
        };
        let counts = |cx: &mut gpui::AsyncApp| -> Vec<usize> {
            view.update(cx, |app, _| {
                let windows: Vec<_> = app.groups.windows().collect();
                let count = |app: &mut Workbench| app.language_told().items.len();
                let counts = windows.into_iter().map(|id| app.seen_from(id, count));
                counts.collect()
            })
        };
        command(cx, "new");
        wait_for!(|app: &Workbench, _: &App| app.language_told().items.len() == 1);
        command(cx, "previous");
        wait_for!(|app: &Workbench, _: &App| app.language_told().items.len() == 2);
        command(cx, auxiliary::MOVE);
        wait_for!(|app: &Workbench, _: &App| app
            .auxiliary_windows()
            .first()
            .is_some_and(|other| other.window.is_some()));
        let other = view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
        for _ in 0..200 {
            editor_windows_probe::picture(cx, other, "");
            draw(cx, "");
            if counts(cx) == [1, 2] {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        assert_eq!(counts(cx), [1, 2]);
        draw(cx, "language-status-main");
        editor_windows_probe::picture(cx, other, "");
        let runs = |app: &Workbench| {
            let line = |line: &&String| line.contains(r#"["rebuild",true]"#);
            app.output.iter().filter(line).count()
        };
        let before = view.read_with(cx, |app, _| runs(app));
        let title = frame::bar::HEIGHT;
        let at = view.read_with(cx, |app, _| app.language_told().indicator.unwrap());
        editor_windows_probe::press(cx, other, at.x.into(), f32::from(at.y) - title);
        editor_windows_probe::picture(cx, other, "language-status-window");
        let rows = view.read_with(cx, |app, _| {
            let main = app.groups.windows().next();
            let shown_in = app.language_status.anchor.map(|(window, _)| window);
            assert!(shown_in.is_some() && shown_in != main, "{shown_in:?}");
            app.language_status.first_row.clone()
        });
        let action = rows.last().unwrap();
        let (x, y) = (f32::from(action.left()) + 10., f32::from(action.center().y));
        editor_windows_probe::press(cx, other, x, y - title);
        wait_for!(|app: &Workbench, _: &App| runs(app) > before);

        view.read_with(cx, |app, _| app.execute("languageState.remove"));
        for _ in 0..200 {
            if counts(cx) == [1, 1] {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        assert_eq!(counts(cx), [1, 1]);
        println!(
            "Verified language status indicator, Escape, pinning, command payload, disposal and an own status for each window."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_WINDOW_STATE_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.window-state-test"));
        view.read_with(cx, |app, _| app.execute("state.read"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["read","#) && line.ends_with(",true]")));
        let changes = |app: &Workbench, suffix: &str| {
            app.output
                .iter()
                .filter(|line| line.contains(r#"["change","#) && line.ends_with(suffix))
                .count()
        };
        view.update(cx, |app, _| app.simulate_idle());
        wait_for!(|app: &Workbench, _: &App| changes(app, ",false]") == 1);
        key(cx, "x");
        wait_for!(|app: &Workbench, _: &App| changes(app, ",true]") == 1);
        view.update(cx, |app, _| app.simulate_idle());
        wait_for!(|app: &Workbench, _: &App| changes(app, ",false]") == 2);
        click(cx, 503., 125.);
        wait_for!(|app: &Workbench, _: &App| changes(app, ",true]") == 2);
        println!(
            "Verified window state at activation and command delivery on idle, keyboard and mouse activity."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_FILE_DECORATIONS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.file-decoration-test"));
        view.read_with(cx, |app, _| app.execute("decoration.start"));
        wait_for!(|app: &Workbench, _: &App| app
            .file_decorations
            .entries
            .get(&file)
            .is_some_and(|d| d.badge.as_deref() == Some("D")));
        view.read_with(cx, |app, cx| {
            assert_eq!(
                app.file_decorations.entries[&root].badge.as_deref(),
                Some("●")
            );
            let d = &app.file_decorations.entries[&file];
            assert_eq!(d.tooltip.as_deref(), Some("Review notes.txt"));
            assert!(
                theme::named_color(cx, d.color.as_deref().unwrap(), theme::palette(cx).sidebar)
                    .is_some()
            );
            assert!(
                app.tabs
                    .iter()
                    .any(|tab| tab.file() == Some(file.as_path()))
            );
        });
        draw(cx, "file-decorations");
        view.read_with(cx, |app, _| app.execute("decoration.change"));
        wait_for!(|app: &Workbench, _: &App| app
            .file_decorations
            .entries
            .get(&file)
            .is_some_and(|d| d.badge.as_deref() == Some("A")));
        view.read_with(cx, |app, _| app.execute("decoration.stop"));
        wait_for!(|app: &Workbench, _: &App| app.file_decorations.entries.is_empty());
        draw(cx, "file-decorations-cleared");
        println!(
            "Verified Explorer, parent folder and editor tab decoration requests, refresh and disposal."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LIVE_INPUT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.quick-input-test"));
        view.read_with(cx, |app, _| app.execute("quick.testLivePick"));
        wait_for!(|app: &Workbench, _: &App| app.live_input().is_some()
            && app.selected == 1
            && app.choices.len() == 3);
        draw(cx, "live-picker");
        // Both labels match. In a list with boxes, no row is active then.
        key(cx, "a");
        wait_for!(|app: &Workbench, _: &App| app.selected == 3 && app.choices.len() == 3);
        key(cx, "down");
        key(cx, "down");
        key(cx, "space");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
            && app
                .output
                .iter()
                .any(|line| line.contains("accepted Alpha,Beta")));
        view.read_with(cx, |app, _| app.execute("quick.testLivePick"));
        wait_for!(|app: &Workbench, _: &App| app.live_input().is_some());
        key(cx, "x");
        wait_for!(
            |app: &Workbench, cx: &App| app.query.read(cx).value().as_ref() == "x"
                && app.choices.len() == 2
                && app.choices[0].title == "Gamma"
        );
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
            && app
                .output
                .iter()
                .any(|line| line.contains("accepted Gamma")));
        view.read_with(cx, |app, _| app.execute("quick.testLiveBox"));
        wait_for!(|app: &Workbench, cx: &App| app.live_input().is_some()
            && app.query.read(cx).selected_range() == (0..3));
        key(cx, "x");
        wait_for!(|app: &Workbench, _: &App| app
            .picker
            .as_ref()
            .and_then(Picker::input)
            .is_some_and(|input| input.validation.is_none()));
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, cx: &App| app.query.read(cx).value().as_ref() == "next"
                && app.query.read(cx).selected_range() == (2..4)
        );
        key(cx, "escape");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
            && app.output.iter().any(|line| line.contains("box hidden")));
        view.read_with(cx, |app, _| app.execute("quick.testPreview"));
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2 && app.picker.is_some());
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
            && app
                .output
                .iter()
                .any(|line| line.contains("preview") && line.contains(",1"))
            && app
                .output
                .iter()
                .any(|line| line.contains("picked") && line.contains(",1")));
        println!(
            "Verified live updates, selections, correction, multi-step input, cancellation and item preview."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_QUICK_INPUT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.quick-input-test"));
        view.read_with(cx, |app, _| app.execute("quick.testInput"));
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
        draw(cx, "");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .picker
            .as_ref()
            .and_then(Picker::input)
            .and_then(|input| input.validation.as_ref())
            .is_some_and(|v| v.message == "Name already taken"));
        view.read_with(cx, |app, cx| {
            assert_eq!(app.query.read(cx).selected_range(), 4..7)
        });
        draw(cx, "input-validation");
        key(cx, "x");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
            && app.output.iter().any(|line| line.contains("🌍x")));
        for accept in [false, true] {
            view.read_with(cx, |app, _| app.execute("quick.testMasked"));
            wait_for!(|app: &Workbench, cx: &App| app.query.read(cx).presentation().is_masked());
            view.read_with(cx, |app, cx| {
                assert_eq!(app.query.read(cx).selected_range(), 0..11);
                assert!(!app.query.read(cx).is_copyable());
            });
            draw(cx, "masked-input");
            key(cx, if accept { "enter" } else { "escape" });
            wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
                && app.output.iter().any(|line| line.contains(if accept {
                    "received 11"
                } else {
                    "cancelled"
                })));
            view.read_with(cx, |app, cx| {
                assert!(app.query.read(cx).value().is_empty());
                assert!(!app.query.read(cx).presentation().is_masked());
                assert!(app.output.iter().all(|line| !line.contains("masked-test")));
            });
        }
        println!(
            "Verified UTF-16 input defaults, asynchronous validation, correction, masked accept and cancellation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_PACK_PROBE").is_some() {
        use crate::installed::{self, plan::Plan};
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.workbench-extension"));
        let dir = installed::for_workspace(&root).unwrap();
        let stage = |manifest: Value| {
            let path = root.join("fixture.vsix");
            let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
            zip.start_file("extension/package.json", SimpleFileOptions::default())
                .unwrap();
            serde_json::to_writer(&mut zip, &manifest).unwrap();
            zip.finish().unwrap();
            installed::stage(&path, &dir).unwrap()
        };
        let pack = stage(json!({
            "publisher":"test", "name":"toolkit", "displayName":"Project Toolkit",
            "version":"1.0.0", "engines":{"vscode":"*"},
            "description":"Developer tools for the current workspace.",
            "extensionPack":["test.helper", "TEST.Helper"],
            "extensionDependencies":["code-gpui.workbench-extension"]
        }));
        let mut plan = Plan::new(
            &dir,
            &installed::list(&dir).unwrap(),
            Default::default(),
            pack,
            "local".into(),
            None,
        )
        .unwrap();
        assert!(plan.missing().unwrap().is_empty());
        let offer = plan.optional_members().unwrap();
        assert_eq!(offer, ["test.helper"]);
        plan.download_with(&offer, |id, _| {
            assert_eq!(id, "test.helper");
            Ok((stage(json!({
                "publisher":"test", "name":"helper", "version":"1.0.0", "engines":{"vscode":"*"},
                "extensionDependencies":["test.toolkit"],"extensionPack":["test.more"]
            })), "fixture".into()))
        }).unwrap();
        assert!(plan.missing().unwrap().is_empty());
        assert_eq!(plan.optional_members().unwrap(), ["test.more"]);
        // Skip the nested offer. Only the approved package and member may load.
        view.downgrade()
            .update_in(cx, |app, w, cx| app.test_install(plan, w, cx).unwrap())
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| app.gallery.pending_install.is_none()
                && app.is_loaded("test.helper")
        );
        assert_eq!(installed::list(&dir).unwrap().len(), 3);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.is_installed("test.toolkit") && !app.is_installed("test.more"));
                app.preview_local("test.toolkit", w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| matches!(&app.tabs[app.active],
            Tab::Extension(page) if matches!(&page.state, details::PageState::Ready{metadata,..} if metadata.members == ["test.helper"] && metadata.dependencies == ["code-gpui.workbench-extension"])));
        click_extension(cx, "Extension Info");
        wait_for!(|app: &Workbench, _: &App| matches!(&app.tabs[app.active],
            Tab::Extension(page) if page.section == details::Section::Info));
        draw(cx, "extension-pack");
        #[cfg(target_os = "macos")]
        {
            click_extension(cx, "Extension Pack");
            click_extension(cx, "test.helper");
            wait_for!(
                |app: &Workbench, _: &App| app.previewing("test.helper", true)
                    && matches!(&app.tabs[app.active], Tab::Extension(page) if matches!(&page.state,
                    details::PageState::Ready{metadata,..} if metadata.members == ["test.more"]))
            );
            view.read_with(cx, |app, cx| assert!(app.gallery.term(cx).is_empty()));
        }
        println!(
            "Verified a reviewed pack, member registration, skipped nested pack and local Extension Info."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_ENABLEMENT_PROBE").is_some() {
        use crate::installed::{self, enablement, plan::Plan};
        let id = "code-gpui.workbench-extension";
        let dependent = "test.dependent";
        wait_for!(|app: &Workbench, _: &App| app.is_loaded(id) && app.is_loaded(dependent));
        let dir = installed::for_workspace(&root).unwrap();
        let package = view.read_with(cx, |app, _| app.installed_package(id).unwrap().clone());
        let original = fs::read(&package).unwrap();
        let stamp = document::Stamp::read(&package);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.testing.running = true;
                app.set_extension_enabled(&package, stamp, false, w, cx)
                    .unwrap();
                app.testing.running = false;
                assert!(enablement::read(&dir).unwrap().is_empty());
                app.extension_paths.push(root.join("missing"));
                app.set_extension_enabled(&package, stamp, false, w, cx)
                    .unwrap();
                app.extension_paths.pop();
                assert!(app.is_loaded(id) && enablement::read(&dir).unwrap().is_empty());
                // An earlier prompt cannot overwrite another window's decision.
                let changed =
                    enablement::change(&dir, &Default::default(), "test.other", false).unwrap();
                assert!(
                    app.set_extension_enabled(&package, stamp, false, w, cx)
                        .is_err()
                );
                assert_eq!(enablement::read(&dir).unwrap(), changed);
                enablement::change(&dir, &changed, "test.other", true).unwrap();
                app.show_side(Sidebar::Extensions, w, cx);
                app.set_extension_enabled(&package, stamp, false, w, cx)
                    .unwrap();
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.gallery.inactive.len() == 2);
        assert_eq!(fs::read(&package).unwrap(), original);
        assert!(enablement::read(&dir).unwrap().contains(id));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(!app.is_loaded(id) && !app.is_loaded(dependent));
                assert!(app.is_loaded("code-gpui.paper-theme"));
                assert_eq!(app.host.as_ref().unwrap().extension_roots.len(), 1);
                assert_eq!(app.local_info(id).unwrap().version, "0.1.0");
                assert!(app.disabled_reason(dependent).unwrap().contains(id));
                let list = |term: &str| {
                    let query = gallery::query::Query::parse(term);
                    app.filtered_extensions(&query)
                };
                assert_eq!(list("@disabled"), [dependent, id]);
                assert_eq!(list("@enabled"), ["code-gpui.paper-theme"]);
                assert_eq!(list("@installed inspector"), [id]);
                app.gallery.disabled.clear();
                assert!(app.start_host(w, cx));
                app.preview_local(id, w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.explicitly_disabled(id)
            && app.gallery.inactive.len() == 2
            && matches!(&app.tabs[app.active],
                Tab::Extension(page) if matches!(page.state, details::PageState::Ready{..})));
        draw(cx, "");
        let update = root.with_file_name("update.vsix");
        sample_archive_version(&update, Some("0.1.1"));
        let staged = installed::stage(&update, &dir).unwrap();
        let plan = Plan::new(
            &dir,
            &installed::list(&dir).unwrap(),
            Default::default(),
            staged,
            "local test".into(),
            None,
        )
        .unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.test_install(plan, w, cx).unwrap())
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| app.gallery.pending_install.is_none()
                && app.local_info(id).is_some_and(|ext| ext.version == "0.1.1")
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.explicitly_disabled(id) && !app.is_loaded(id));
                assert!(
                    app.set_extension_enabled(&package, stamp, true, w, cx)
                        .is_err()
                );
                app.set_extension_enabled(&package, document::Stamp::read(&package), true, w, cx)
                    .unwrap();
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.is_loaded(id) && app.is_loaded(dependent));
        assert!(enablement::read(&dir).unwrap().is_empty());
        println!(
            "Verified workspace enablement, restart safety, suspended dependencies, disabled VSIX update and reactivation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_OUTPUT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let invoke = |cx: &mut gpui::AsyncApp, channel: usize, calls: Value| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":"test.output","args":[channel,calls]}))
            })
        };
        let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                .unwrap();
        };
        let body = |app: &Workbench, cx: &App| {
            app.channels
                .editor
                .as_ref()
                .map(|e| e.read(cx).value().to_string())
                .unwrap_or_default()
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
            .unwrap();
        invoke(
            cx,
            0,
            json!([
                ["append", "const answer = "],
                ["appendLine", "42;"],
                ["show", true]
            ]),
        );
        wait_for!(|app: &Workbench, cx: &App| app.bottom_visible
            && app.bottom == Bottom::Output
            && body(app, cx) == "const answer = 42;\n");
        handle
            .update(cx, |_, w, cx| {
                let editor = view.read(cx).tabs[0].editor().unwrap();
                assert!(editor.focus_handle(cx).is_focused(w));
            })
            .unwrap();
        invoke(cx, 1, json!([["appendLine", "other"], ["hide"]]));
        invoke(cx, 0, json!([["replace", "retained 😺"], ["append", "!"]]));
        // Hidden smoke windows do not redraw until explicitly requested.
        // The editor snapshot coalesces all pending fragments at render time.
        wait_for!(|app: &Workbench, _: &App| app.bottom_visible
            && app
                .channels
                .active()
                .is_some_and(|ch| ch.text() == "retained 😺!"));
        draw(cx, "");
        view.read_with(cx, |app, cx| assert_eq!(body(app, cx), "retained 😺!"));
        command(cx, "workbench.action.showOutputChannels");
        for ch in ["t", "o", "o", "l", "s", "enter"] {
            key(cx, ch);
        }
        wait_for!(|app: &Workbench, cx: &App| body(app, cx) == "other\n");
        key(cx, "x");
        draw(cx, "output-channels");
        view.read_with(cx, |app, cx| assert_eq!(body(app, cx), "other\n"));
        command(cx, "workbench.output.action.clearOutput");
        draw(cx, "");
        view.read_with(cx, |app, cx| assert_eq!(body(app, cx), ""));
        invoke(cx, 2, json!([["warn", "Attention"], ["show"]]));
        wait_for!(|app: &Workbench, cx: &App| body(app, cx).contains("[warning] Attention"));
        command(cx, "output.level");
        for ch in ["t", "r", "a", "c", "e", "enter"] {
            key(cx, ch);
        }
        wait_for!(
            |app: &Workbench, _: &App| app.channels.active().and_then(|c| c.level) == Some(1)
        );
        invoke(cx, 2, json!([["trace", "Enabled"]]));
        wait_for!(|app: &Workbench, _: &App| app
            .channels
            .active()
            .is_some_and(|ch| ch.text().contains("[trace] Enabled")));
        draw(cx, "output-log");
        view.read_with(cx, |app, cx| {
            assert!(body(app, cx).contains("[trace] Enabled"))
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let id = app.channels.selected.clone().unwrap();
                let visibility = |visible| host::OutputChannel::Visibility {
                    id: id.clone(),
                    visible,
                };
                app.command(&Cmd("workbench.action.showOutputChannels"), w, cx);
                app.channel_event(visibility(false), w, cx);
                assert!(app.channels.selected.is_none());
                assert!(!app.choices.iter().any(|c| c.title == "Diagnostics"));
                app.dismiss(w, cx);
                app.choose_output(Some(id.clone()), true, w, cx);
                assert!(app.channels.selected.is_none());
                app.channel_event(visibility(true), w, cx);
                assert!(app.channels.selected.is_none());
                app.choose_output(Some(id), false, w, cx);
                assert!(body(app, cx).contains("[trace] Enabled"));
            })
            .unwrap();
        invoke(cx, 2, json!([["hide"]]));
        wait_for!(|app: &Workbench, _: &App| !app.bottom_visible);
        invoke(cx, 0, json!([["show"]]));
        wait_for!(|app: &Workbench, cx: &App| app.bottom_visible && body(app, cx) == "retained 😺!");
        invoke(cx, 0, json!([["dispose"]]));
        wait_for!(|app: &Workbench, _: &App| app.channels.selected.is_none()
            && app.channels.items.len() == 2);
        println!(
            "Verified isolated output channels, focus, read-only selection, replacement, clear, hide, disposal and log levels."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RECOMMENDATIONS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.paper-theme"));
        key(cx, "cmd-shift-x");
        wait_for!(|app: &Workbench, _: &App| app.recommended_extensions("") == ["local.review"]);
        draw(cx, "workspace-recommendations");
        view.read_with(cx, |app, cx| {
            assert!(app.gallery.term(cx).is_empty());
            assert!(!app.gallery.searching && app.gallery.results.is_empty());
            assert!(app.gallery.installing.is_none());
        });
        let mut suggestions = (0..100)
            .map(|i| format!("local.other{i}"))
            .collect::<Vec<_>>();
        suggestions.push("local.changed".to_owned());
        fs::write(
            root.join(".vscode/extensions.json"),
            serde_json::to_vec(&json!({"recommendations":suggestions})).unwrap(),
        )
        .unwrap();
        key(cx, "cmd-shift-x");
        wait_for!(
            |app: &Workbench, _: &App| app.recommended_extensions("").len() == 100
                && app.is_recommended("local.changed")
        );
        let filter = |cx: &mut gpui::AsyncApp, term: &str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.set_extension_query(term.to_owned(), w, cx);
                })
                .unwrap();
            draw(cx, "");
            view.read_with(cx, |app, cx| {
                assert!(!app.gallery.searching && app.gallery.results.is_empty());
                assert_eq!(app.gallery.term(cx), term);
            });
        };
        filter(cx, "@ins");
        cx.background_executor()
            .timer(Duration::from_millis(420))
            .await;
        view.read_with(cx, |app, _| {
            assert!(!app.gallery.searching && app.gallery.error.is_none())
        });
        filter(cx, "@recommended CHAN");
        view.read_with(cx, |app, _| {
            assert_eq!(
                app.filtered_extensions(&gallery::query::Query::parse("@recommended CHAN")),
                ["local.changed"]
            );
        });
        filter(cx, "@enabled paper");
        draw(cx, "filtered-extensions");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.previewing("code-gpui.paper-theme", true));
        key(cx, "cmd-shift-x");
        filter(cx, "@installed code-gpui Inspector");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.previewing("code-gpui.workbench-extension", true));
        println!(
            "Verified workspace recommendations, refresh, local filters and keyboard preview without a registry search."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_PARALLEL_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        let watch = |name: &str| {
            json!({
                "label": name, "type":"process", "command":"node",
                "args":["-e","console.log(process.argv[1] + ' ready'); setInterval(() => {}, 500);","--", name],
                "presentation":{"reveal":"never","close":true}
            })
        };
        fs::write(
            root.join(".vscode/tasks.json"),
            json!({"version":"2.0.0","tasks":[watch("Compiler"),watch("Tests")]}).to_string(),
        )
        .unwrap();
        let run = |cx: &mut gpui::AsyncApp, name: &str| {
            view.read_with(cx, |a, _| {
                a.send(json!({
                    "type":"command","id":"workbench.action.tasks.runTask","args":[name]
                }))
            });
        };
        let command = |cx: &mut gpui::AsyncApp, name| {
            view.downgrade()
                .update_in(cx, |a, w, cx| a.command(&Cmd(name), w, cx))
                .unwrap();
        };
        run(cx, "Compiler");
        wait_for!(|a: &Workbench, _: &App| a.tasks.reviewing().is_some());
        let first = view.read_with(cx, |a, _| a.tasks.reviewing().unwrap());
        run(cx, "Tests");
        wait_for!(|a: &Workbench, _: &App| a
            .tasks
            .label()
            .is_some_and(|s| s.starts_with("2 pending")));
        draw(cx, "task-parallel-reviews");
        view.update(cx, |a, cx| {
            assert_eq!(a.tasks.reviewing(), Some(first));
            a.answer_task(first, true, cx);
            assert_ne!(a.tasks.reviewing(), Some(first));
            a.answer_task(first, false, cx); // stale clicks cannot cancel the next approval
            a.answer_task(a.tasks.reviewing().unwrap(), true, cx);
        });
        wait_for!(|a: &Workbench, _: &App| a.tasks.contains("Tests ready"));
        command(cx, "runningTasks");
        wait_for!(
            |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::TaskRuns(_)))
                && a.choices.len() == 2
        );
        draw(cx, "task-parallel-picker");
        let choose = |cx: &mut gpui::AsyncApp, title: &str| {
            let ix = view.read_with(cx, |a, _| {
                a.choices.iter().position(|c| c.title == title).unwrap()
            });
            for _ in 0..ix {
                key(cx, "down");
            }
            key(cx, "enter");
        };
        choose(cx, "Compiler");
        wait_for!(|a: &Workbench, _: &App| a.tasks.contains("Compiler ready")
            && !a.tasks.contains("Tests ready"));
        draw(cx, "task-parallel-output");
        command(cx, "stopTask");
        wait_for!(|a: &Workbench, _: &App| a.choices.len() == 2);
        choose(cx, "Compiler");
        wait_for!(|a: &Workbench, _: &App| a.tasks.count_running() == 1);
        command(cx, "runningTasks");
        wait_for!(|a: &Workbench, _: &App| a.tasks.contains("Tests ready")
            && !a.tasks.contains("Compiler ready"));
        command(cx, "restartTask");
        wait_for!(|a: &Workbench, _: &App| a.tasks.reviewing().is_some());
        view.update(cx, |a, cx| {
            a.answer_task(a.tasks.reviewing().unwrap(), true, cx)
        });
        wait_for!(|a: &Workbench, _: &App| a.tasks.contains("Tests ready"));
        command(cx, "stopTasks");
        wait_for!(|a: &Workbench, _: &App| !a.tasks.busy());
        command(cx, "switchTask");
        wait_for!(|a: &Workbench, _: &App| a.choices.len() == 3);
        choose(cx, "Compiler");
        wait_for!(|a: &Workbench, _: &App| a.tasks.contains("Compiler ready"));
        println!(
            "Verified independent task reviews, PTY output, targeted stop, restart, terminate all and task history."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_TERMINAL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let keys = settings::profile().unwrap().join("keybindings.json");
        let chord = if cfg!(windows) {
            "ctrl+k ctrl+j"
        } else {
            "cmd+k cmd+j"
        };
        fs::File::create_new(keys).unwrap().write_all(json!([{
            "key":chord, "command":"workbench.action.tasks.restartTask", "args":"Unrelated task"
        }]).to_string().as_bytes()).unwrap();
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_shortcut("restartTask", "", cx)
            .contains(' '));
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/tasks.json"),
            json!({"version":"2.0.0","tasks":[{
                "label":"Ask for a build target","type":"process","command":"node","group":"build",
                "presentation":{"focus":true},
                "args":["-e", r#"if (!process.stdin.isTTY) process.exit(3);
                process.on('SIGTERM', () => {});
                console.log('Target?');
                process.stdin.once('data', data => {
                    console.log('Building ' + data.toString().trim());
                    process.exit(7);
                })"#]
            }]})
            .to_string(),
        )
        .unwrap();
        #[cfg(unix)]
        let mut previous_pid = None;
        for action in ["buildTask", "rerunTask", "restartTask"] {
            if action == "buildTask" {
                key(cx, "cmd-shift-b");
                wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
                key(cx, "enter");
            } else {
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        app.command(&Cmd("showTasks"), w, cx);
                    })
                    .unwrap();
                draw(
                    cx,
                    if action == "rerunTask" {
                        "task-rerun"
                    } else {
                        "task-restart"
                    },
                );
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.command(&Cmd(action), w, cx))
                    .unwrap();
            }
            wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
            #[cfg(unix)]
            if let Some(pid) = previous_pid.take() {
                // SAFETY: signal 0 checks whether the previous process exists.
                assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
                assert_eq!(
                    std::io::Error::last_os_error().raw_os_error(),
                    Some(libc::ESRCH)
                );
            }
            view.update(cx, |app, cx| {
                app.answer_task(app.tasks.reviewing().unwrap(), true, cx);
            });
            wait_for!(|app: &Workbench, cx: &App| app.bottom == Bottom::Terminal
                && app
                    .active_terminal()
                    .is_some_and(|t| t.read(cx).contents().contains("Target?"))
                && app.tasks.contains("Target?"));
            if action == "rerunTask" {
                key(cx, "cmd-k");
                key(cx, "cmd-j");
                wait_for!(|app: &Workbench, _: &App| app
                    .toast
                    .as_ref()
                    .is_some_and(|(_, text)| text.contains("No matching standalone task")));
                #[cfg(unix)]
                {
                    previous_pid = Some(view.read_with(cx, |app, cx| {
                        app.active_terminal().unwrap().read(cx).pid().unwrap() as i32
                    }));
                }
            } else if action == "restartTask" {
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.close_terminal(w, cx))
                    .unwrap();
                wait_for!(
                    |app: &Workbench, _: &App| !app.tasks.busy() && app.active_terminal().is_none()
                );
            } else if action == "buildTask" {
                key(cx, "d");
                key(cx, "e");
                key(cx, "v");
                key(cx, "enter");
                wait_for!(|app: &Workbench, cx: &App| !app.tasks.busy()
                    && app.tasks.contains("Building dev")
                    && app
                        .active_terminal()
                        .is_some_and(|t| t.read(cx).all_text().contains("Building dev")));
                draw(cx, "interactive-task");
                view.read_with(cx, |app, _| assert_eq!(app.tasks.exit_code(), Some(7)));
            }
        }
        println!(
            "Verified task PTY, keyboard input, output mirroring, exit code, rerun, restart and cancellation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TASK_INPUTS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/tasks.json"),
            json!({"version":"2.0.0", "tasks":[{
                "label":"Build sample", "type":"process", "group":"build", "command":"node",
                "args":["-e", "console.log(process.argv.slice(1).join(' '))", "--",
                    "${input:profile}", "${input:name}", "${input:target}"]
            }],"inputs":[
                {"id":"profile","type":"pickString","description":"Build profile", "default":"dev",
                    "options":["prod",{"label":"Development","value":"dev"}]},
                {"id":"name","type":"promptString","description":"Project name","default":"sample"},
                {"id":"target","type":"command","command":"input.value","args":{"value":"app"}}
            ]})
            .to_string(),
        )
        .unwrap();
        for approve in [false, true] {
            key(cx, "cmd-shift-b");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app
                    .choices
                    .first()
                    .is_some_and(|c| c.title == "Build sample"));
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app
                    .choices
                    .first()
                    .is_some_and(|c| c.title == "Development: dev" && c.detail == "(Default)"));
            key(cx, "enter");
            wait_for!(|app: &Workbench, cx: &App| app.picker.is_some()
                && app.query.read(cx).value().as_ref() == "sample");
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| app.tasks.input_command());
            draw(cx, "task-input-command");
            view.update(cx, |app, cx| {
                let id = app.tasks.reviewing().unwrap();
                app.answer_task(id, approve, cx);
                assert_eq!(app.tasks.busy(), approve);
            });
        }
        wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
        view.update(cx, |app, cx| {
            assert!(!app.tasks.input_command() && !app.tasks.contains("dev sample app"));
            app.answer_task(app.tasks.reviewing().unwrap(), true, cx);
        });
        wait_for!(
            |app: &Workbench, _: &App| !app.tasks.busy() && app.tasks.contains("dev sample app")
        );
        println!(
            "Verified native task inputs, command cancellation, retry and separate process review."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LINKS_PROBE").is_some() {
        use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let sample = root.join("links.txt");
        let target = root.join("target.txt");
        fs::write(&sample, "😀 [[target.txt]] https://example.org/").unwrap();
        fs::write(&target, "Heading\n12345\n").unwrap();
        let inside = Pos {
            line: 0,
            character: 7,
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&sample, Some(inside), w, cx));
            })
            .unwrap();
        draw(cx, "");
        wait_for!(|app: &Workbench, cx: &App| app.link_at_cursor(cx));
        let editor = view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            let ranges = doc.link_layer.as_ref().unwrap().get_ranges(cx);
            assert_eq!(ranges.len(), 2);
            assert_eq!(&doc.text[ranges[0].clone()], "target.txt");
            assert_eq!(&doc.text[ranges[1].clone()], "https://example.org/");
            doc.editor.clone()
        });
        key(cx, "cmd-k");
        key(cx, "cmd-i");
        wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_some());
        draw(cx, "document-links");
        key(cx, "escape");
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let state = editor.read(cx);
                let offset = inside.byte(state.text());
                let position = state
                    .range_to_bounds(&(offset..offset + 1))
                    .unwrap()
                    .center();
                let modifiers = keystroke("cmd-k", cx).modifiers;
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: gpui::MouseButton::Left,
                        click_count: 1,
                        position,
                        modifiers,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: gpui::MouseButton::Left,
                        click_count: 1,
                        position,
                        modifiers,
                    }),
                    cx,
                );
            })
            .unwrap();
        wait_for!(
            |app: &Workbench, cx: &App| app.active_path() == Some(&target)
                && app.tabs[app.active].doc().unwrap().current_selection(cx)
                    == (
                        Pos {
                            line: 1,
                            character: 1
                        },
                        Pos {
                            line: 1,
                            character: 4
                        }
                    )
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&sample, Some(inside), w, cx));
            })
            .unwrap();
        draw(cx, "");
        wait_for!(|app: &Workbench, cx: &App| app.link_at_cursor(cx));
        view.read_with(cx, |app, _| app.execute("test.openLink"));
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&target));
        let plain = root.join("no-host.txt");
        fs::write(
            &plain,
            format!(
                "See {}#L2,2-L2,5",
                url::Url::from_file_path(&target).unwrap()
            ),
        )
        .unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.host_task = None;
                app.clear_host(w, cx);
                assert!(app.open_file(&plain, Some(inside), w, cx));
                assert!(app.host.is_none());
            })
            .unwrap();
        draw(cx, "");
        wait_for!(|app: &Workbench, cx: &App| app.link_at_cursor(cx));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_document_link(w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, cx: &App| app.active_path() == Some(&target)
                && app.tabs[app.active].doc().unwrap().current_selection(cx).1
                    == Pos {
                        line: 1,
                        character: 4
                    }
        );
        println!(
            "Verified document links, hover, modified click, file range, Open Link command and host-free file navigation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_COLOR_SETTINGS_PROBE").is_some() {
        wait_for!(|app: &Workbench, cx: &App| app.host.is_none()
            && theme::palette(cx).sidebar == 0x221144);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.pick(Picker::Themes, w, cx))
            .unwrap();
        for ch in ["l", "i", "g", "h", "t", "space", "2", "enter"] {
            key(cx, ch);
        }
        wait_for!(|_: &Workbench, cx: &App| theme::palette(cx).sidebar == 0xffede3);
        let path = root.join(".vscode/settings.json");
        let settings = settings::read(&path, json!({})).unwrap();
        assert_eq!(settings["workbench.colorTheme"], "Light 2026");
        assert_eq!(
            settings["workbench.colorCustomizations"]["sideBar.background"],
            "#221144"
        );
        draw(cx, "theme-overrides");
        fs::write(path, r#"{"workbench.colorTheme":"Default Light Modern"}"#).unwrap();
        wait_for!(|app: &Workbench, cx: &App| app.host.is_none()
            && theme::palette(cx).sidebar == 0xf8f8f8);
        println!(
            "Verified theme overrides, native persistence without a host, settings reload and reset."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_COLORS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.themes.iter().any(|theme| theme.label == "Paper"));
        let quiet = "notifications.toggleDoNotDisturbMode";
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notice_command(quiet, w, cx))
            .unwrap();
        view.update(cx, |app, _| app.execute("fixture.splitPty"));
        wait_for!(|app: &Workbench, cx: &App| app
            .active_terminal()
            .is_some_and(|t| t.read(cx).contents().contains("Right pane")));
        let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
        term.update(cx, |t, cx| {
            t.write_data(
                "\r\n\x1b[44m      \x1b[104m      \x1b[48;2;135;47;118m      \x1b[0m\r\n",
                cx,
            )
        });
        for (name, shade) in [
            ("terminal-dark", [36, 114, 200]),
            ("terminal-paper", [20, 82, 134]),
        ] {
            if name == "terminal-paper" {
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.pick(Picker::Themes, w, cx))
                    .unwrap();
                for ch in ["p", "a", "p", "e", "r", "enter"] {
                    key(cx, ch);
                }
                wait_for!(|_: &Workbench, cx: &App| theme::palette(cx).editor == 0xfffaf0);
            }
            draw(cx, name);
            let frame = handle
                .update(cx, |_, w, _| w.render_to_image().unwrap())
                .unwrap();
            for rgb in [shade, [135, 47, 118]] {
                assert!(
                    frame.pixels().filter(|p| p.0[..3] == rgb).take(50).count() == 50,
                    "{name} missing {rgb:?}"
                );
            }
        }
        println!(
            "Verified terminal ANSI recoloring and true color preservation in live split panes."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_FIND_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        // The messages of the fixture would cover the terminal at the right.
        let quiet = "notifications.toggleDoNotDisturbMode";
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notice_command(quiet, w, cx))
            .unwrap();
        view.update(cx, |app, _| app.execute("fixture.splitPty"));
        wait_for!(|app: &Workbench, cx: &App| {
            let panes = app.terminals.visible();
            panes.len() == 2
                && app.active_terminal() == Some(&panes[1])
                && panes[1].read(cx).contents().contains("Right pane")
        });
        draw(cx, "");
        let panes = view.read_with(cx, |app, _| app.terminals.visible());
        let right = &panes[1];
        right.update(cx, |term, cx| {
            let spacer = "output line\r\n".repeat(26);
            term.write_data(
                &format!("old 🎯 QQ\r\n{spacer}middle qq\r\n{spacer}recent qq\r\n"),
                cx,
            );
        });
        let open = if cfg!(target_os = "macos") {
            "cmd-f"
        } else {
            "ctrl-f"
        };
        key(cx, open);
        key(cx, "q");
        key(cx, "q");
        let status = |cx: &App| right.read(cx).find_status(cx);
        wait_for!(|_: &Workbench, cx: &App| status(cx).as_deref() == Some("3 of 3"));
        key(cx, "enter");
        wait_for!(
            |_: &Workbench, cx: &App| status(cx).as_deref() == Some("2 of 3")
                && right.read(cx).contents().contains("middle qq")
        );
        draw(cx, "terminal-find");
        key(cx, "shift-enter");
        key(cx, "f3");
        wait_for!(
            |_: &Workbench, cx: &App| status(cx).as_deref() == Some("1 of 3")
                && right.read(cx).contents().contains("old 🎯 QQ")
        );
        key(cx, "shift-f3");
        wait_for!(
            |_: &Workbench, cx: &App| status(cx).as_deref() == Some("3 of 3")
                && right.read(cx).contents().contains("recent qq")
        );
        right.update(cx, |t, cx| t.write_data("more qq\r\n", cx));
        wait_for!(|_: &Workbench, cx: &App| status(cx).as_deref() == Some("3 of 4"));
        key(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-alt-c"
            } else {
                "alt-c"
            },
        );
        wait_for!(|_: &Workbench, cx: &App| status(cx).as_deref() == Some("3 of 3"));
        click(cx, 500., 612.);
        key(cx, open);
        key(cx, "q");
        wait_for!(
            |_: &Workbench, cx: &App| panes[0].read(cx).find_status(cx).as_deref()
                == Some("No results")
                && status(cx).as_deref() == Some("3 of 3")
        );
        key(cx, "escape");
        key(cx, "x");
        wait_for!(
            |_: &Workbench, cx: &App| panes[0].read(cx).find_status(cx).is_none()
                && panes[0].read(cx).contents().contains("input x")
                && !panes[0].read(cx).contents().contains("input q")
        );
        click(cx, 900., 612.);
        key(cx, "escape");
        key(cx, "y");
        wait_for!(|_: &Workbench, cx: &App| status(cx).is_none()
            && right.read(cx).contents().contains("input y")
            && !right.read(cx).contents().contains("input q"));
        println!(
            "Verified terminal Find over scrollback, navigation, case, live output and independent split input."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_SPLIT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, _| app.execute("fixture.splitPty"));
        wait_for!(|app: &Workbench, cx: &App| {
            let panes = app.terminals.visible();
            panes.len() == 2
                && panes[0].read(cx).contents().contains("Left pane")
                && panes[1].read(cx).contents().contains("Right pane")
                && app.active_terminal() == Some(&panes[1])
        });
        draw(cx, "terminal-split");
        let panes = view.read_with(cx, |app, _| app.terminals.visible());
        let sizes = |cx: &App| {
            panes
                .iter()
                .map(|pane| pane.read(cx).contents().matches("size ").count())
                .collect::<Vec<_>>()
        };
        let before = view.read_with(cx, |_, cx| sizes(cx));
        drag(cx, 740., 612., 630., 612.);
        draw(cx, "terminal-resized");
        wait_for!(|_: &Workbench, cx: &App| sizes(cx)
            .iter()
            .zip(&before)
            .all(|(after, before)| after > before));
        click(cx, 500., 612.);
        key(cx, "x");
        wait_for!(
            |app: &Workbench, cx: &App| app.active_terminal() == Some(&panes[0])
                && panes[0].read(cx).contents().contains("input x")
                && !panes[1].read(cx).contents().contains("input x")
                && app
                    .output
                    .iter()
                    .any(|line| line.contains(r#""active":"Left""#))
        );
        key(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-alt-right"
            } else {
                "alt-right"
            },
        );
        key(cx, "y");
        wait_for!(
            |app: &Workbench, cx: &App| app.active_terminal() == Some(&panes[1])
                && panes[1].read(cx).contents().contains("input y")
        );
        view.update(cx, |app, _| app.execute("fixture.dispose"));
        wait_for!(
            |app: &Workbench, _: &App| app.terminals.visible().len() == 1
                && app.active_terminal() == Some(&panes[0])
        );
        key(cx, "z");
        wait_for!(|_: &Workbench, cx: &App| panes[0].read(cx).contents().contains("input z"));
        drop(panes);
        key(cx, "ctrl-shift-5");
        wait_for!(
            |app: &Workbench, cx: &App| app.terminals.visible().len() == 2
                && app.active_terminal().unwrap().read(cx).pid().is_some()
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let shell = app.active_terminal().cloned();
                app.clear_host(w, cx);
                assert_eq!(app.terminals.visible().len(), 1);
                assert_eq!(app.active_terminal(), shell.as_ref());
                app.close_terminal(w, cx);
                assert!(!app.bottom_visible && app.active_terminal().is_none());
            })
            .unwrap();
        println!(
            "Verified split terminal layout, drag resizing, pointer and keyboard focus, host cleanup and shell lifetime."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TERMINAL_COMPLETION_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, _| app.execute("fixture.suggest"));
        wait_for!(|app: &Workbench, cx: &App| app
            .active_terminal()
            .is_some_and(|term| term.read(cx).contents() == "$ git "));
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, cx: &App| app
            .active_terminal()
            .is_some_and(|term| term.read(cx).selected_suggestion() == Some("--help")));
        draw(cx, "terminal-suggestions");
        key(cx, "escape");
        wait_for!(|app: &Workbench, cx: &App| app
            .active_terminal()
            .is_some_and(|term| term.read(cx).selected_suggestion().is_none()));
        key(cx, "-");
        wait_for!(|app: &Workbench, cx: &App| app
            .active_terminal()
            .is_some_and(|term| term.read(cx).selected_suggestion() == Some("--help")));
        key(cx, "down");
        key(cx, "tab");
        wait_for!(
            |app: &Workbench, cx: &App| app.active_terminal().is_some_and(|term| term
                .read(cx)
                .contents()
                == "$ git --version"
                && term.read(cx).selected_suggestion().is_none())
        );
        draw(cx, "terminal-suggestion-insert");
        println!(
            "Verified terminal completion registration, explicit and automatic requests, dismissal and replacement without execution."
        );
        return;
    }
    #[cfg(unix)]
    if std::env::var_os("CODE_GPUI_TERMINAL_FIXES_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, _| app.execute("fixture.integrated"));
        wait_for!(|app: &Workbench, _: &App| app.terminal_fixes().is_some());
        draw(cx, "terminal-lightbulb");
        key(cx, "cmd-.");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.len() == 4
            && app.choices[0].title == "Explain result 42");
        draw(cx, "terminal-quick-fixes");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#""same":true"#)));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("workbench.action.terminal.showQuickFixes"), w, cx)
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.len() == 4
            && app.choices[1].title == "Insert: echo inserted-42");
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, cx: &App| app.terminal_fixes().is_none()
            && app
                .active_terminal()
                .is_some_and(|term| term.read(cx).contents().contains("echo inserted-42")));
        draw(cx, "terminal-quick-fix-insert");
        view.update(cx, |app, _| app.execute("fixture.dispose"));
        wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_none());
        println!(
            "Verified terminal quick fixes from a real Bash execution, shortcut, command arguments and insertion."
        );
        return;
    }
    #[cfg(unix)]
    if std::env::var_os("CODE_GPUI_SHELL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, _| app.execute("fixture.integrated"));
        wait_for!(|app: &Workbench, cx: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#""integrated":true"#))
            && app
                .active_terminal()
                .is_some_and(|term| term.read(cx).contents().contains("Result 42")));
        draw(cx, "shell-integration");
        view.update(cx, |app, _| app.execute("fixture.dispose"));
        wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_none());
        println!(
            "Verified extension shell integration with native PTY, command output, working directory and exit status."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_FOLDING_PROBE").is_some() {
        let sample = root.join("fold.js");
        let text = "first();\nsecond();\nthird();\nlast();";
        fs::write(&sample, text).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&sample, Some(Pos::default()), w, cx));
            })
            .unwrap();
        draw(cx, "");
        let editor = view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().editor.clone()
        });
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).fold_candidates().len() == 2);
        key(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-alt-["
            } else {
                "cmd-shift-["
            },
        );
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).display_map().is_folded_at(0));
        draw(cx, "folded-editor");
        editor.read_with(cx, |state, _| {
            assert!(state.display_map().is_buffer_line_hidden(1));
            assert!(state.display_map().is_buffer_line_hidden(2));
            assert!(!state.display_map().is_buffer_line_hidden(3));
        });
        key(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-alt-]"
            } else {
                "cmd-shift-]"
            },
        );
        wait_for!(|_: &Workbench, cx: &App| editor
            .read(cx)
            .display_map()
            .folded_ranges()
            .is_empty());
        key(cx, "cmd-k");
        key(cx, "cmd-0");
        wait_for!(
            |_: &Workbench, cx: &App| editor.read(cx).display_map().folded_ranges().len() == 2
        );
        view.update(cx, |app, cx| {
            let point = Pos {
                line: 2,
                character: 2,
            };
            app.set_selection(app.active, point, point, cx);
        });
        wait_for!(|_: &Workbench, cx: &App| editor
            .read(cx)
            .display_map()
            .folded_ranges()
            .is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("editor.foldAllBlockComments"), w, cx)
            })
            .unwrap();
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).display_map().is_folded_at(1));
        key(cx, "cmd-k");
        key(cx, "cmd-j");
        wait_for!(|_: &Workbench, cx: &App| editor
            .read(cx)
            .display_map()
            .folded_ranges()
            .is_empty());
        view.read_with(cx, |app, _| {
            assert!(!app.tabs[app.active].dirty());
            assert_eq!(app.tabs[app.active].doc().unwrap().text.as_ref(), text);
        });
        println!("Verified native folding, extension regions, keyboard chords and source reveal.");
        return;
    }
    if std::env::var_os("CODE_GPUI_WEBVIEW_RESTORE_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let worker = |app: &Workbench, event: &str| {
            let event = format!("Worker panel {event}");
            app.output.iter().any(|line| line.contains(&event))
        };
        view.read_with(cx, |app, _| app.execute("test.workerPanel"));
        wait_for!(|app: &Workbench, _: &App| worker(app, "page 1 job 1"));
        let worker_id =
            view.read_with(cx, |app, _| app.tabs[app.active].pane().unwrap().id.clone());
        draw(cx, "");
        view.read_with(cx, |app, _| app.execute("test.openSerialized"));
        let expected = json!({"page":17,"label":"東京 😀"});
        let received = |app: &Workbench, restored: bool| {
            app.output
                .iter()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .any(|value| value["restored"] == restored && value["state"] == expected)
        };
        wait_for!(|app: &Workbench, _: &App| received(app, false));
        // Cover a retained worker across a real tab switch. Its second reply
        // replaces the HTML and a fresh worker must start at job one again.
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.panel_index(&worker_id).unwrap();
                assert_ne!(app.active, ix);
                app.activate(ix, w, cx);
                app.execute("test.workerPanel");
            })
            .unwrap();
        draw(cx, "");
        wait_for!(|app: &Workbench, _: &App| worker(app, "page 2 job 1"));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(worker(app, "page 1 job 2"));
                assert_eq!(app.panel_index(&worker_id), Some(app.active));
                app.close(app.active, w, cx);
                assert!(app.panel_index(&worker_id).is_none());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| worker(app, "disposed"));
        view.read_with(cx, |app, _| {
            assert!(!worker(app, "failed"), "{:?}", app.output)
        });
        println!(
            "Verified a native webview Blob worker, resource denial, typed-array transfer, hidden tab retention, HTML replacement and disposal."
        );
        let first = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                let drafts = app.webview_drafts();
                assert_eq!(drafts.len(), 1);
                let first = drafts[0].id.clone();
                assert_eq!(drafts[0].owner, "test.serializer");
                assert_eq!(
                    serde_json::from_str::<Value>(drafts[0].state.as_ref().unwrap()).unwrap(),
                    expected
                );
                app.finish_session(false).unwrap();
                app.host_task = None;
                app.clear_host(w, cx);
                app.pending_webviews.clear();
                app.session.take();
                assert!(app.tabs.is_empty());
                first
            })
            .unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                // Reacquire the same workspace session and recover only from disk.
                app.start_session(w, cx);
                assert_eq!(app.pending_webviews[0].id, first);
                assert!(app.start_host(w, cx));
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.pending_webviews.is_empty() && received(app, true));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert_eq!(app.tabs.len(), 1);
                assert_ne!(app.webview_drafts()[0].id, first);
                assert!(
                    app.output
                        .iter()
                        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                        .any(|value| value["title"] == "Saved Panel" && value["state"] == expected)
                );
                app.close(app.active, w, cx);
                assert!(app.webview_drafts().is_empty());
                assert!(app.start_host(w, cx));
                assert!(app.pending_webviews.is_empty());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| assert!(app.tabs.is_empty()));
        println!(
            "Verified native webview state, disk recovery, serializer activation and close cleanup."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_CUSTOM_BACKUP_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("edited.bytegrid");
        fs::write(&path, [0, 255]).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&path, None, w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .tabs
            .get(app.active)
            .and_then(Tab::binary)
            .is_some_and(|editor| editor.pane.access.enable_scripts));
        let edit = |app: &Workbench, _: &App| {
            let editor = app.tabs[app.active].binary().unwrap();
            app.send(json!({"type":"webviewMessage","id":editor.pane.id,
                "message":{"type":"edit","index":0,"value":79}}));
        };
        view.read_with(cx, edit);
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .binary()
            .is_some_and(|editor| editor.dirty && editor.backed_up));
        assert_eq!(fs::read(&path).unwrap(), [0, 255]);
        let first = view.read_with(cx, |app, _| {
            app.tabs[app.active].binary().unwrap().pane.id.clone()
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.start_host(w, cx));
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .tabs
            .get(app.active)
            .and_then(Tab::binary)
            .is_some_and(|editor| editor.pane.access.enable_scripts
                && editor.pane.id != first
                && editor.dirty
                && editor.backed_up));
        view.read_with(cx, |app, _| app.binary_action(app.active, "save", false));
        wait_for!(|app: &Workbench, _: &App| app
            .tabs
            .get(app.active)
            .and_then(Tab::binary)
            .is_some_and(|editor| !editor.dirty));
        assert_eq!(fs::read(&path).unwrap(), [79, 255]);
        view.read_with(cx, |app, _| {
            assert!(
                app.session
                    .as_ref()
                    .unwrap()
                    .custom_drafts()
                    .unwrap()
                    .is_empty()
            )
        });
        println!("Verified provider backup, dirty restart recovery, save and metadata cleanup.");
        let copy = root.join("recovered.bytegrid");
        view.read_with(cx, |app, _| {
            let editor = app.tabs[app.active].binary().unwrap();
            app.send(json!({"type":"webviewMessage","id":editor.pane.id,
                "message":{"type":"edit","index":1,"value":12}}));
        });
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .binary()
            .is_some_and(|editor| editor.dirty && editor.backed_up));
        fs::write(&path, [7, 8, 9]).unwrap();
        let original = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.active;
                let id = app.tabs[ix].tab_id();
                app.tab_action(&tabs::TabAction::Pin(id, true), w, cx);
                app.save(ix, Some(copy.clone()), w, cx).unwrap();
                ix
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.index(&path).is_none()
            && app.index(&copy) == Some(original)
            && app.active == original
            && app.tabs[original].binary().is_some_and(|e| !e.dirty));
        assert_eq!(fs::read(&path).unwrap(), [7, 8, 9]);
        assert_eq!(fs::read(&copy).unwrap(), [79, 12]);
        view.read_with(cx, |app, _| {
            assert!(app.groups.is_pinned(original));
            assert!(
                app.session
                    .as_ref()
                    .unwrap()
                    .custom_drafts()
                    .unwrap()
                    .is_empty()
            );
        });
        println!(
            "Verified binary Save As preserves the changed source file and pinned tab position."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_SWITCH_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let cargo = root.join("Cargo.toml");
        let source = root.join("src/main.rs");
        let ctrl = |cx: &mut gpui::AsyncApp, pressed: bool| {
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_event(
                        gpui::PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
                            modifiers: gpui::Modifiers {
                                control: pressed,
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .unwrap();
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&cargo, None, w, cx));
                assert!(app.open_file(&source, None, w, cx));
                assert!(app.open_file(&file, None, w, cx));
            })
            .unwrap();
        ctrl(cx, true);
        key(cx, "ctrl-tab");
        wait_for!(
            |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Editors(_)))
                && a.choices.len() == 3
                && a.choices[a.selected].title == "main.rs"
                && a.active_path() == Some(&file)
        );
        key(cx, "ctrl-tab");
        wait_for!(|a: &Workbench, _: &App| a.choices[a.selected].title == "Cargo.toml");
        key(cx, "ctrl-shift-tab");
        wait_for!(|a: &Workbench, _: &App| a.choices[a.selected].title == "main.rs");
        draw(cx, "editor-switch-mru");
        ctrl(cx, false);
        wait_for!(|a: &Workbench, _: &App| a.picker.is_none() && a.active_path() == Some(&source));
        ctrl(cx, true);
        key(cx, "ctrl-shift-tab");
        wait_for!(|a: &Workbench, _: &App| a.choices[a.selected].title == "Cargo.toml");
        key(cx, "escape");
        ctrl(cx, false);
        wait_for!(|a: &Workbench, _: &App| a.picker.is_none() && a.active_path() == Some(&source));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.pin_tab(app.active, true, cx);
                app.command(&Cmd("workbench.action.moveEditorToRightGroup"), w, cx);
                app.execute(editor_switch::SHOW_MRU);
            })
            .unwrap();
        wait_for!(
            |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Editors(_)))
                && a.choices.len() == 3
                && a.choices[0].title == "main.rs"
                && a.choices[0].group.as_deref() == Some("Group 2")
                && a.choices[0].detail.ends_with("Active · Pinned")
        );
        key(cx, "escape");
        key(cx, "cmd-p");
        for ch in ["e", "d", "t", "space"] {
            key(cx, ch);
        }
        wait_for!(
            |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Editors(_)))
                && a.choices.len() == 3
                && a.choices[0].title == "notes.txt"
                && a.choices[2].title == "main.rs"
        );
        draw(cx, "editor-switch-groups");
        for ch in ["c", "a", "r", "g"] {
            key(cx, ch);
        }
        wait_for!(
            |a: &Workbench, _: &App| a.choices.len() == 1 && a.choices[0].title == "Cargo.toml"
        );
        key(cx, "enter");
        wait_for!(
            |a: &Workbench, _: &App| a.groups.focused() == 0 && a.active_path() == Some(&cargo)
        );
        ctrl(cx, true);
        key(cx, "ctrl-tab");
        wait_for!(|a: &Workbench, _: &App| a.choices.len() == 2
            && a.choices[a.selected].title == "notes.txt");
        ctrl(cx, false);
        wait_for!(|a: &Workbench, _: &App| a.active_path() == Some(&file));
        println!(
            "Verified editor order, filtered cross-group navigation, pinning and Ctrl+Tab release/cancel."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_VIEW_COLUMNS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let run = |cx: &mut gpui::AsyncApp, action: &str| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":"gpui.inspectDocument","args":[action]}))
            })
        };
        let reported =
            |app: &Workbench, expected: &str| app.output.iter().any(|line| line.contains(expected));
        run(cx, "file");
        wait_for!(
            |app: &Workbench, _: &App| reported(app, "Columns file 4 active 1")
                && app.groups.len() == 4
                && app.groups.focused() == 0
                && app.groups.selected(3) == Some(1)
                && app.groups.indices(1).is_empty()
                && app.groups.indices(2).is_empty()
        );
        view.read_with(cx, |app, cx| {
            let first = app.tabs[0].tab_id();
            let second = app.tabs[1].tab_id();
            let doc = app.tabs[1].doc().unwrap();
            let path = doc.path.as_deref().unwrap();
            assert_eq!(doc.snapshot(false)["tabId"], second);
            assert_eq!(doc.selection_event("command")["tabId"], second);
            let change = |id: &str| {
                serde_json::from_value::<host::Change>(json!({
                    "tabId":id,"path":path,"version":doc.version,"text":"replacement"
                }))
                .unwrap()
            };
            assert!(app.stage_changes(vec![change(&first)], None, cx).is_err());
            assert!(app.stage_changes(vec![change(&second)], None, cx).is_ok());
        });
        draw(cx, "view-columns");
        key(cx, "cmd-4");
        wait_for!(|app: &Workbench, _: &App| app.groups.focused() == 3);
        run(cx, "provider");
        wait_for!(
            |app: &Workbench, _: &App| reported(app, "Columns provider 5 active 4")
                && app.groups.len() == 5
                && app.groups.focused() == 3
                && app.groups.selected(4) == Some(2)
        );
        run(cx, "panel");
        wait_for!(
            |app: &Workbench, _: &App| app.groups.len() == 9 && app.groups.selected(8) == Some(3)
        );
        run(cx, "check");
        wait_for!(|app: &Workbench, _: &App| reported(app, "Columns panel 9 active 4"));
        run(cx, "reveal");
        wait_for!(|app: &Workbench, _: &App| app.groups.len() == 5
            && app.groups.selected(4) == Some(3)
            && app.tabs.len() == 4);
        run(cx, "check");
        wait_for!(|app: &Workbench, _: &App| reported(app, "Columns panel 5 active 4"));
        run(cx, "close");
        wait_for!(
            |app: &Workbench, _: &App| reported(app, "Columns close true")
                && app.groups.len() == 4
                && app.groups.focused() == 2
        );
        run(cx, "check");
        wait_for!(|app: &Workbench, _: &App| reported(app, "Columns panel 4 active 3"));
        key(cx, "cmd-2");
        wait_for!(|app: &Workbench, _: &App| app.groups.focused() == 1
            && app.active == NO_EDITOR
            && app.tabs.len() == 4);
        key(cx, "cmd-n");
        wait_for!(|app: &Workbench, _: &App| app.groups.focused() == 1
            && app.tabs.len() == 5
            && app.groups.len() == 4);
        draw(cx, "view-columns-filled");
        println!(
            "Verified sparse editor columns through Nine, provider and webview Beside, active editor preservation, empty group closure and reuse."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_PREVIEW_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        let cargo = root.join("Cargo.toml");
        let source = root.join("src/main.rs");
        click(cx, 130., 125.);
        wait_for!(
            |app: &Workbench, _: &App| app.active_path() == Some(cargo.as_path())
                && app.groups.is_preview(app.active)
        );
        click(cx, 120., 103.);
        click(cx, 125., 125.);
        wait_for!(
            |app: &Workbench, _: &App| app.active_path() == Some(source.as_path())
                && app.groups.is_preview(app.active)
                && app.index(&cargo).is_none()
        );
        draw(cx, "preview-tabs");
        click_count(cx, 460., 52., 2);
        wait_for!(|app: &Workbench, _: &App| !app.groups.is_preview(app.active));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.preview_file(&cargo, None, w, cx));
                assert_eq!(app.tabs.len(), 3);
                assert!(app.groups.is_preview(app.active));
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |s, cx| s.replace_all("dirty", w, cx));
                app.changed(app.active, w, cx);
                assert!(!app.groups.is_preview(app.active));
                assert!(app.preview_file(&file, None, w, cx));
                assert!(!app.groups.is_preview(app.active));
                let next = root.join("other.txt");
                fs::write(&next, "text").unwrap();
                assert!(app.open_text(
                    &next,
                    host::Placement {
                        background: true,
                        ..Default::default()
                    },
                    w,
                    cx
                ));
                assert!(app.open_text(
                    &next,
                    host::Placement {
                        preview: Some(true),
                        ..Default::default()
                    },
                    w,
                    cx
                ));
                assert!(app.groups.is_preview(app.active));
                assert!(app.tabs[app.index(&cargo).unwrap()].dirty());
            })
            .unwrap();
        key(cx, "cmd-k");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| !app.groups.is_preview(app.active));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let path = root.join("preview.txt");
                fs::write(&path, "preview").unwrap();
                assert!(app.preview_file(&path, None, w, cx));
                assert!(app.groups.is_preview(app.active));
                app.settings.user["workbench.editor.enablePreview"] = json!(false);
                app.apply_settings(cx);
                assert!(!app.groups.is_preview(app.active));
                let permanent = root.join("permanent.txt");
                fs::write(&permanent, "permanent").unwrap();
                assert!(app.preview_file(&permanent, None, w, cx));
                assert!(!app.groups.is_preview(app.active));
                assert!(app.index(&path).is_some());
            })
            .unwrap();
        println!(
            "Verified preview replacement, double-click, dirty protection, extension preload, Keep Open and settings."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SCM_GUTTER_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("scm"), w, cx))
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| !a.scm.entries.is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.execute("compare.markers");
                app.focus_editor(w, cx);
                let mut lines: Vec<_> = (1..=24).map(|i| format!("Original line {i}")).collect();
                lines.remove(17);
                lines[10] = "Modified line".into();
                lines.insert(3, "New line".into());
                app.tabs[app.active]
                    .doc()
                    .unwrap()
                    .editor
                    .update(cx, |editor, cx| editor.replace_all(lines.join("\n"), w, cx));
                app.set_selection(app.active, Pos::default(), Pos::default(), cx);
            })
            .unwrap();
        // The invisible test window needs a frame to reconcile visible models.
        draw(cx, "");
        wait_for!(|a: &Workbench, cx: &App| a.gutters.check_layers(cx, 3, 3));
        draw(cx, "scm-gutter");
        for (shortcut, line) in [
            ("alt-f5", 3),
            ("alt-f5", 11),
            ("alt-shift-f5", 3),
            ("alt-shift-f5", 18),
        ] {
            key(cx, shortcut);
            wait_for!(|a: &Workbench, cx: &App| a.tabs[a.active]
                .doc()
                .unwrap()
                .current_selection(cx)
                .1
                .line
                == line);
        }
        for (setting, gutter, ruler) in [("overview", 0, 3), ("gutter", 3, 0)] {
            view.update(cx, |app, cx| {
                app.settings.user["scm.diffDecorations"] = json!(setting);
                app.apply_settings(cx);
            });
            draw(cx, "");
            wait_for!(|a: &Workbench, cx: &App| a.gutters.check_layers(cx, gutter, ruler));
        }
        view.update(cx, |app, cx| {
            app.settings.user["scm.diffDecorations"] = json!("none");
            app.apply_settings(cx);
        });
        draw(cx, "");
        wait_for!(|a: &Workbench, _: &App| a.gutters.idle());
        println!(
            "Verified native change markers, overview ruler, keyboard navigation and settings."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_MANAGED_PROBE").is_some() {
        const CHECK: &str = "workbench.action.remote.checkManagedConnection";
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == CHECK));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_commands_filtered(CHECK, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .first()
            .is_some_and(|row| row.title.contains("Check Managed Connection")));
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| matches!(&app.picker,Some(Picker::Extension{title:Some(title),items:None,..}) if title=="Check Managed Connection")
        );
        for ch in ["t", "e", "s", "t"] {
            key(cx, ch);
        }
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.progress.is_empty()
            && app
                .output
                .iter()
                .any(|line| line.contains("Managed connection verified by local.managed")));
        view.read_with(cx, |app, _| app.execute("test.managed"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"[["resolve","test",1],"open","send","drain","end"]"#)));
        println!(
            "Verified resolver selection, managed connection approval, data delivery, drain and disposal."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RELATED_SEARCH_PROBE").is_some() {
        const RELATED: &str = "workbench.action.searchSettingsAndCommandsWithProvider";
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == RELATED));
        view.read_with(cx, |app, _| app.execute(RELATED));
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 3
            && app.choices[0].title == "test.recommendations");
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. }))
                && app.choices.is_empty()
        );
        for ch in ["t", "a", "b"] {
            key(cx, ch);
        }
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 5
            && app.choices[1].title == "editor.tabSize");
        key(cx, "down");
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, cx: &App| matches!(&app.tabs[app.active], Tab::Settings(page)
            if page.filter.read(cx).value().as_ref() == "editor.tabSize")
        );
        println!("Verified extension suggestions open a filtered native Settings editor.");
        return;
    }
    let enterprise = std::env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some();
    if enterprise || std::env::var_os("CODE_GPUI_DEVICE_PROBE").is_some() {
        const LIST: &str = "workbench.mcp.listServer";
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == LIST));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_commands_filtered(LIST, w, cx))
            .unwrap();
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1
            && app.choices[0].title == "Device fixture");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.progress.is_empty()
            && app.choices.len() == 2
            && app.choices[1].title == "device.authorized");
        view.read_with(cx, |app, _| {
            assert!(app.output.iter().all(|line| !line.contains("private-")
                && !line.contains("SAMPLE-123")
                && !line.contains("EXAMPLE")
                && !line.contains("eyJhbG")));
        });
        key(cx, "escape");
        if enterprise {
            println!(
                "Verified enterprise device sign-in, signed assertion, public resource client approval and MCP inspection."
            );
        } else {
            println!(
                "Verified device provider discovery, registration, sign-in approval and scoped MCP inspection."
            );
        }
        return;
    }
    if std::env::var_os("CODE_GPUI_MCP_PROBE").is_some() {
        const LIST: &str = "workbench.mcp.listServer";
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == LIST));
        view.read_with(cx, |app, _| app.execute(LIST));
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1
            && app.choices[0].title == "Fixture MCP");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.progress.is_empty()
            && app.choices.len() == 5
            && app.choices[1].title == "fixture.first"
            && app.choices[2].title == "fixture.second"
            && app.choices[3].title == "Sample resource"
            && app.choices[4].title == "Sample prompt");
        let log = fs::read_to_string(root.join("mcp-fixture.log")).unwrap();
        assert!(log.ends_with("closed\n") && !log.contains("tools/call"));
        key(cx, "escape");
        println!("Verified MCP review, local capability inspection and process shutdown.");
        return;
    }
    if std::env::var_os("CODE_GPUI_SPEECH_PROBE").is_some() {
        const READ: &str = "workbench.action.speech.readSelection";
        let path = root.join("speech.txt");
        let reported =
            |app: &Workbench, expected: &str| app.output.iter().any(|line| line.contains(expected));
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == READ));
        view.read_with(cx, |app, _| {
            // The probe runs in a hidden window. Model the focus event before
            // listening, using only the fixture's synthetic speech provider.
            app.send(json!({"type":"windowState","focused":true}));
            app.send(json!({"type":"command","id":"test.speech","args":["mode","native"]}));
        });
        wait_for!(|app: &Workbench, _: &App| reported(app, "speech fixture ready"));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, Some(Pos::default()), w, cx));
            })
            .unwrap();
        key(cx, "cmd-a");
        wait_for!(|app: &Workbench, cx: &App| app.tabs[app.active]
            .editor()
            .is_some_and(|e| e.read(cx).selected_range() == (0..6)));
        wait_for!(|app: &Workbench, _: &App| reported(app, "speech selection ready"));
        view.read_with(cx, |app, _| app.execute(READ));
        wait_for!(
            |app: &Workbench, _: &App| reported(app, "selection read") && app.progress.is_empty()
        );
        view.read_with(cx, |app, _| {
            app.execute("workbench.action.speech.startDictation")
        });
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.as_str() == "voice sample 🌈"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "source");
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.speech","args":["mode","wait"]}));
        });
        wait_for!(|app: &Workbench, _: &App| reported(app, r#""done""#));
        view.read_with(cx, |app, _| {
            app.execute("workbench.action.speech.recognizeKeyword")
        });
        wait_for!(|app: &Workbench, _: &App| app
            .progress
            .values()
            .any(|p| p.cancellable && p.title.contains("local.speech")));
        view.read_with(cx, |app, _| {
            let id = app
                .progress
                .values()
                .find(|p| p.title.contains("local.speech"))
                .unwrap()
                .id;
            app.send(json!({"type":"cancelProgress","id":id}));
        });
        wait_for!(|app: &Workbench, _: &App| app.progress.is_empty() && reported(app, "cancelled"));
        println!(
            "Verified native speech approvals, reading, reviewed dictation and keyword cancellation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SEMANTIC_SEARCH_PROBE").is_some() {
        const SEARCH: &str = "workbench.action.semanticSearch";
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == SEARCH));
        view.read_with(cx, |app, _| app.execute(SEARCH));
        wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. })));
        for ch in ["f", "i", "n", "d"] {
            key(cx, ch);
        }
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2
            && app.choices[0].title == "test.js:1:2"
            && app.choices[1].title == "queue");
        key(cx, "enter");
        wait_for!(|app: &Workbench, cx: &App| app.active_path()
            == Some(root.join("test.js").as_path())
            && app.tabs[app.active]
                .editor()
                .is_some_and(|e| e.read(cx).selected_text() == "our"));
        println!("Verified approved extension search and opening an exact selected source range.");
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_PROFILES_PROBE").is_some() {
        const DEFAULTS: &str = "testing.selectDefaultTestProfiles";
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.testing-fixture"));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("workbench.view.testing"), w, cx)
            })
            .unwrap();
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == DEFAULTS));
        view.read_with(cx, |app, _| app.execute(DEFAULTS));
        wait_for!(
            |app: &Workbench, _: &App| app.choices.len() == 3 && app.choices[0].title == "Run"
        );
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2
            && app.choices[1].title == "Alternate");
        key(cx, "down");
        key(cx, "space");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("testing.runAll"), w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.testing.history_size == 1
            && app.test_log().contains("Alternate task")
            && app.test_log().contains("wrong result"));
        println!(
            "Verified multiple default test profiles from the native picker through one shared run."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TEST_HISTORY_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        let command = |cx: &mut gpui::AsyncApp, name: &'static str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(name), w, cx))
                .unwrap();
        };
        command(cx, "testing.runAll");
        wait_for!(|a: &Workbench, _: &App| a.testing.history_size == 1
            && a.test_log().contains("wrong result"));
        command(cx, "testing.debugAll");
        wait_for!(|a: &Workbench, _: &App| a.testing.history_size == 2
            && a.test_log().contains("Debug task"));
        command(cx, "testing.showHistory");
        wait_for!(|a: &Workbench, _: &App| a.picker.is_some() && a.choices.len() == 2);
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|a: &Workbench, _: &App| a.testing.historical.is_some()
            && a.testing
                .items
                .iter()
                .any(|i| i.label == "Failing" && i.state == "failed")
            && a.test_log().contains("Expected: 1"));
        draw(cx, "test-run-history");
        command(cx, "testing.showMostRecentOutput");
        wait_for!(|a: &Workbench, _: &App| a.testing.historical.is_none()
            && a.test_log().contains("Debug task"));
        command(cx, "testing.clearTestResults");
        wait_for!(|a: &Workbench, _: &App| a.testing.history_size == 0 && a.test_log().is_empty());
        println!("Verified native test run history, selection, live results and clearing.");
        return;
    }
    if std::env::var_os("CODE_GPUI_CONTINUOUS_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("testing.startContinuousRun"), w, cx);
            })
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| a.testing.watching
            && !a.testing.running
            && a.test_log().contains("Continuous Suite #1")
            && a.testing
                .items
                .iter()
                .any(|i| i.watch == Some(host::testing::Watch::Inherited)));
        let change = |cx: &mut gpui::AsyncApp, value: &'static str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.tabs[app.active]
                        .doc()
                        .unwrap()
                        .editor
                        .update(cx, |editor, cx| editor.replace_all(value, w, cx));
                })
                .unwrap();
        };
        change(cx, "fail");
        wait_for!(|a: &Workbench, _: &App| a.testing.watching
            && a.test_log().contains("Changed input failed")
            && a.testing.items.iter().any(|i| i.state == "failed"));
        draw(cx, "continuous-testing");
        change(cx, "hold");
        wait_for!(|a: &Workbench, _: &App| a.testing.watching
            && a.testing.running
            && a.test_log().contains("Continuous Suite #3"));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("testing.stopContinuousRun"), w, cx);
            })
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| !a.testing.watching
            && !a.testing.running
            && a.test_log().contains("Current run cancelled")
            && a.output
                .iter()
                .any(|line| line.contains("Stopped watching Suite")));
        println!(
            "Verified automatic test reruns, failures, and cancellation via the native Testing view."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_HOVER_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_INLINE_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_VISUALIZER_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_PARALLEL_PROBE").is_some()
        || std::env::var_os("CODE_GPUI_DEBUG_CONSOLES_PROBE").is_some()
    {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug");
        let program = root.join("demo.counter");
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::copy(
            sample.join(".vscode/launch.json"),
            root.join(".vscode/launch.json"),
        )
        .unwrap();
        fs::copy(sample.join("demo.counter"), &program).unwrap();
        let editor = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                app.toast = None;
                app.open_file(&program, Some(Pos::default()), w, cx);
                app.tabs[app.active].doc().unwrap().editor.clone()
            })
            .unwrap();
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|item| item.title == "Debug Counter"));
        key(cx, "enter");
        if std::env::var_os("CODE_GPUI_DEBUG_VISUALIZER_PROBE").is_some() {
            wait_for!(|app: &Workbench, _: &App| app
                .debug
                .variables
                .get(&1)
                .and_then(|items| items.first())
                .is_some_and(|v| v.visualizer.is_some()));
            view.read_with(cx, |app, _| {
                app.variable_action("visualize", app.debug.variables[&1][0].visualizer.unwrap())
            });
            wait_for!(|app: &Workbench, _: &App| app
                .choices
                .first()
                .is_some_and(|c| c.title == "Digit tree"));
            key(cx, "enter");
            wait_for!(
                |app: &Workbench, _: &App| app.debug.variables[&1][0].name == "Digits of count"
            );
            let handle = view.read_with(cx, |app, _| {
                app.debug.variables[&1][0].visualization.unwrap()
            });
            view.read_with(cx, |app, _| app.variable_action("variables", handle));
            wait_for!(|app: &Workbench, _: &App| app
                .debug
                .variables
                .get(&handle)
                .and_then(|items| items.first())
                .and_then(|decimal| app.debug.variables.get(&decimal.reference))
                .and_then(|items| items.first())
                .is_some_and(|units| units.editable && units.name == "Units"));
            let parent = view.read_with(cx, |app, _| app.debug.variables[&handle][0].reference);
            view.read_with(cx, |app, _| {
                app.variable_action(
                    "editVisualization",
                    app.debug.variables[&parent][0].visualization.unwrap(),
                )
            });
            wait_for!(|app: &Workbench, cx: &App| app.picker.is_some()
                && app.query.read(cx).value().as_ref() == "0");
            key(cx, "cmd-a");
            key(cx, "9");
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| app.debug.variables[&parent][0].value == "9");
            draw(cx, "debug-visualization");
            view.read_with(cx, |app, _| {
                app.variable_action("resetVisualization", handle)
            });
            wait_for!(
                |app: &Workbench, _: &App| app.debug.variables[&1][0].name == "count"
                    && app.debug.variables[&1][0].value == "0"
                    && app.debug.variables.keys().all(|id| *id >= 0)
            );
            key(cx, "shift-f5");
            wait_for!(|app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle);
            println!(
                "Verified visualizer picker, tree expansion, editing and restoration of the original debug variable."
            );
            return;
        }
        if std::env::var_os("CODE_GPUI_DEBUG_CONSOLES_PROBE").is_some() {
            let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                    .unwrap();
            };
            let ready = |app: &Workbench, name: &str| {
                app.debug.name == name
                    && app.debug.context.is_some()
                    && app.debug.variables.contains_key(&1)
                    && app.repl.enabled()
            };
            let evaluate = |cx: &mut gpui::AsyncApp| {
                command(cx, "debug.evaluate");
                for letter in ["c", "o", "u", "n", "t", "enter"] {
                    key(cx, letter);
                }
            };
            wait_for!(|app: &Workbench, _: &App| ready(app, "Debug Counter")
                && app.bottom_visible
                && app.bottom == Bottom::Debug);
            evaluate(cx);
            wait_for!(|app: &Workbench, _: &App| app
                .repl
                .output()
                .back()
                .is_some_and(|v| v == "0"));
            key(cx, "x");
            command(cx, "debug.selectAndStart");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app
                    .choices
                    .get(1)
                    .is_some_and(|c| c.title == "Counter from ten"));
            key(cx, "down");
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| ready(app, "Counter from ten"));
            view.read_with(cx, |app, cx| {
                assert!(app.repl.input.read(cx).value().is_empty());
                assert!(!app.repl.output().iter().any(|v| v == "0"));
            });
            evaluate(cx);
            wait_for!(|app: &Workbench, _: &App| app
                .repl
                .output()
                .back()
                .is_some_and(|v| v == "10"));
            key(cx, "y");
            command(cx, "debug.selectConsole");
            wait_for!(|app: &Workbench, _: &App| matches!(
                app.picker,
                Some(Picker::DebugConsoles(_))
            ) && app
                .choices
                .first()
                .is_some_and(|c| c.title == "Debug Counter"));
            draw(cx, "debug-console-selector");
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| ready(app, "Debug Counter"));
            view.read_with(cx, |app, cx| {
                assert_eq!(app.repl.input.read(cx).value().as_ref(), "x");
                assert_eq!(app.repl.output().back().unwrap(), "0");
            });
            key(cx, "up");
            view.read_with(cx, |app, cx| {
                assert_eq!(app.repl.input.read(cx).value().as_ref(), "count");
            });
            key(cx, "down");
            command(cx, "debug.clearConsole");
            view.read_with(cx, |app, cx| {
                assert!(app.repl.output().is_empty());
                assert_eq!(app.repl.input.read(cx).value().as_ref(), "x");
            });
            key(
                cx,
                if cfg!(target_os = "macos") {
                    "cmd-shift-]"
                } else {
                    "ctrl-pagedown"
                },
            );
            wait_for!(|app: &Workbench, _: &App| ready(app, "Counter from ten"));
            view.read_with(cx, |app, cx| {
                assert_eq!(app.repl.input.read(cx).value().as_ref(), "y");
                assert_eq!(app.repl.output().back().unwrap(), "10");
            });
            draw(cx, "debug-consoles");
            command(cx, "debug.stop");
            wait_for!(|app: &Workbench, _: &App| app.debug.sessions.len() == 1
                && ready(app, "Debug Counter"));
            command(cx, "debug.nextConsole");
            view.read_with(cx, |app, _| {
                assert_eq!(app.debug.name, "Debug Counter");
                assert!(!app.repl.enabled());
                assert!(app.repl.output().iter().any(|v| v == "10"));
            });
            draw(cx, "debug-console-ended");
            command(cx, "debug.clearConsole");
            view.read_with(cx, |app, cx| {
                assert!(ready(app, "Debug Counter"));
                assert_eq!(app.repl.input.read(cx).value().as_ref(), "x");
                assert!(app.repl.output().is_empty());
            });
            command(cx, "debug.stopAll");
            wait_for!(|app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle);
            println!(
                "Verified independent debug consoles, input, history, navigation and ended output."
            );
            return;
        }
        if std::env::var_os("CODE_GPUI_DEBUG_PARALLEL_PROBE").is_some() {
            let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                    .unwrap();
            };
            let paused = |app: &Workbench, name: &str, value: &str| {
                app.debug.name == name
                    && app.debug.status == host::debug::Status::Paused
                    && app.debug.variables.get(&1).is_some_and(|items| {
                        items.iter().any(|v| v.name == "count" && v.value == value)
                    })
            };
            wait_for!(|app: &Workbench, _: &App| paused(app, "Debug Counter", "0"));
            key(cx, "f10");
            wait_for!(|app: &Workbench, _: &App| paused(app, "Debug Counter", "2"));
            command(cx, "debug.selectAndStart");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app
                    .choices
                    .get(1)
                    .is_some_and(|c| c.title == "Counter from ten"));
            key(cx, "down");
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| app.debug.sessions.len() == 2
                && app.debug.sessions[0].group != app.debug.sessions[1].group
                && paused(app, "Counter from ten", "10"));
            draw(cx, "debug-parallel");
            command(cx, "debug.selectSession");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app
                    .choices
                    .first()
                    .is_some_and(|c| c.title == "Debug Counter")
                && app
                    .choices
                    .iter()
                    .any(|c| c.title == "Start a New Debug Session"));
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| paused(app, "Debug Counter", "2"));
            key(cx, "shift-f5");
            wait_for!(|app: &Workbench, _: &App| app.debug.sessions.len() == 1
                && paused(app, "Counter from ten", "10"));
            key(cx, "f10");
            wait_for!(|app: &Workbench, _: &App| paused(app, "Counter from ten", "12"));
            command(cx, "debug.selectAndStart");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app
                    .choices
                    .get(2)
                    .is_some_and(|c| c.title == "Compare counters"));
            key(cx, "down");
            key(cx, "down");
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| app
                .choices
                .iter()
                .any(|c| c.title == "Start Another Instance"));
            key(cx, "enter");
            wait_for!(|app: &Workbench, _: &App| app.debug.sessions.len() == 3
                && app.debug.show_stop_group()
                && paused(app, "Debug Counter", "0")
                && app
                    .debug
                    .sessions
                    .iter()
                    .all(|s| s.status == host::debug::Status::Paused));
            draw(cx, "debug-parallel-group");
            command(cx, "debug.stopGroup");
            wait_for!(|app: &Workbench, _: &App| app.debug.sessions.len() == 1
                && paused(app, "Counter from ten", "12"));
            command(cx, "debug.stopAll");
            wait_for!(
                |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                    && app.debug.sessions.is_empty()
                    && app.debug.context.is_none()
            );
            println!("Verified independent paused sessions, selection, group stop and stop all.");
            return;
        }
        if std::env::var_os("CODE_GPUI_DEBUG_INLINE_PROBE").is_some() {
            let shown = |app: &Workbench, line, expected: &str| {
                app.layers.shown_inlays.get(&editor.entity_id()).is_some_and(|hints|
                    hints.len() == 1 && hints[0].position == lsp_types::Position::new(line, 5)
                        && matches!(&hints[0].label, lsp_types::InlayHintLabel::String(label) if label == expected))
            };
            let clear = |app: &Workbench| {
                app.layers
                    .shown_inlays
                    .get(&editor.entity_id())
                    .is_some_and(Vec::is_empty)
            };
            // A hidden test window doesn't get regular display frames. Drive
            // the same draw pass that starts GPUI's inlay debounce on screen.
            macro_rules! wait_inlays {
                ($condition:expr) => {{
                    for _ in 0..120 {
                        draw(cx, "");
                        if view.read_with(cx, $condition) {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(40))
                            .await;
                    }
                    assert!(view.read_with(cx, $condition), "{}", stringify!($condition));
                }};
            }
            wait_inlays!(|app: &Workbench, _: &App| shown(app, 0, "count = 0"));
            key(cx, "f10");
            wait_inlays!(|app: &Workbench, _: &App| shown(app, 1, "count = 2"));
            draw(cx, "debug-inline");
            view.update(cx, |app, cx| {
                app.set_preference(true, "debug.inlineValues", json!("off"), cx)
            });
            wait_inlays!(|app: &Workbench, _: &App| clear(app));
            view.update(cx, |app, cx| {
                app.set_preference(true, "debug.inlineValues", json!("auto"), cx)
            });
            wait_inlays!(|app: &Workbench, _: &App| shown(app, 1, "count = 2"));
            key(cx, "shift-f5");
            wait_inlays!(
                |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                    && clear(app)
            );
            view.read_with(cx, |app, _| {
                let doc = app.tabs[app.active].doc().unwrap();
                assert!(!doc.dirty());
                assert_eq!(doc.text.as_ref(), fs::read_to_string(&program).unwrap());
            });
            println!(
                "Verified native inline values on step, setting changes and stop without buffer edits."
            );
            return;
        }
        let value =
            |app: &Workbench, expected: &str| hovers_probe::says(app).concat().contains(expected);
        wait_for!(|app: &Workbench, _: &App| app.debug.context.is_some());
        key(cx, "cmd-k");
        key(cx, "cmd-i");
        wait_for!(|app: &Workbench, _: &App| value(app, "count: number = 0"));
        draw(cx, "debug-hover");
        key(cx, "f10");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.frames.first().is_some_and(|f| f.line == 2)
                && app.hovers.card.is_none()
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("debug.showHover"), w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| value(app, "count: number = 2"));
        key(cx, "shift-f5");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                && app.hovers.card.is_none()
        );
        println!("Verified debugger hover at the caret and invalidation on step and stop.");
        return;
    }
    if std::env::var_os("CODE_GPUI_FUNCTION_BREAKPOINTS_PROBE").is_some() {
        use super::debug::{DebugInput, FunctionEdit, FunctionField};
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug");
        let program = root.join("demo.counter");
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::copy(
            sample.join(".vscode/launch.json"),
            root.join(".vscode/launch.json"),
        )
        .unwrap();
        fs::copy(sample.join("demo.counter"), &program).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.toast = None;
                app.open_file(&program, None, w, cx);
                app.command(&Cmd("debug.functionAdd"), w, cx);
                assert!(matches!(
                    app.picker,
                    Some(Picker::Debug(DebugInput::Function(_)))
                ));
            })
            .unwrap();
        for ch in ["p", "r", "i", "n", "t", "enter"] {
            key(cx, ch);
        }
        wait_for!(|app: &Workbench, _: &App| app
            .debug
            .functions
            .first()
            .is_some_and(|bp| bp.function_name == "print"));
        let id = view.read_with(cx, |app, _| app.debug.functions[0].id.clone());
        let edit = |cx: &mut gpui::AsyncApp, field, value: Option<&'static str>| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.edit_function(&FunctionEdit::at(&id, field), w, cx);
                    if let Some(value) = value {
                        assert!(matches!(
                            app.picker,
                            Some(Picker::Debug(DebugInput::Function(_)))
                        ));
                        app.query.update(cx, |q, cx| q.set_value(value, w, cx));
                    }
                })
                .unwrap();
            if value.is_some() {
                key(cx, "enter");
            }
        };
        edit(cx, FunctionField::Condition, Some("count > 1"));
        wait_for!(
            |app: &Workbench, _: &App| app.debug.functions[0].condition.as_deref()
                == Some("count > 1")
        );
        edit(cx, FunctionField::Enabled, None);
        wait_for!(|app: &Workbench, _: &App| !app.debug.functions[0].enabled);
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.iter().any(|item| item.title == "Debug Counter"));
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .debug
            .frames
            .first()
            .is_some_and(|frame| frame.line == 1));
        edit(cx, FunctionField::Enabled, None);
        wait_for!(|app: &Workbench, _: &App| app.debug.functions[0].verified == Some(true));
        edit(cx, FunctionField::HitCondition, Some("2"));
        wait_for!(
            |app: &Workbench, _: &App| app.debug.functions[0].hit_condition.as_deref() == Some("2")
                && app.debug.functions[0].verified == Some(true)
        );
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app.debug.reason.as_deref()
            == Some("function breakpoint")
            && app
                .debug
                .frames
                .first()
                .is_some_and(|frame| frame.line == 5));
        draw(cx, "function-breakpoints");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = super::debug::list::Row::Function(id.clone());
                app.row_command(super::debug::list::REMOVE, &row, w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.debug.functions.is_empty());
        key(cx, "shift-f5");
        wait_for!(|app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle);
        println!(
            "Verified adding, editing, enabling, hitting and removing native function breakpoints."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_EXCEPTION_INFO_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/launch.json"),
            json!({
                "configurations": [{
                    "name":"Database", "type":"inline", "request":"launch", "program":file,
                    "exceptionCaps": { "supportsExceptionInfoRequest":true }
                }]
            })
            .to_string(),
        )
        .unwrap();
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.iter().any(|item| item.title == "Database"));
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.debug.status == host::debug::Status::Running);
        let emit = |cx: &mut gpui::AsyncApp, command: &str, args: Value| {
            view.update(cx, |app, _| {
                app.send(json!({
                    "type":"command", "id":"inline.loaded", "args":[command,args],
                }))
            });
        };
        emit(
            cx,
            "stopWithInfo",
            json!({
                "event":{"threadId":2,"text":"Waiting for details"}, "name":"OldError", "delay":true
            }),
        );
        wait_for!(|app: &Workbench, _: &App| !app.debug.frames.is_empty()
            && app
                .debug
                .exception_info
                .as_ref()
                .and_then(|i| i.description.as_deref())
                == Some("Waiting for details"));
        key(cx, "f5");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Running
                && app.debug.exception_info.is_none()
        );
        emit(cx, "stopWithInfo", json!({"event":{"threadId":2}}));
        wait_for!(|app: &Workbench, _: &App| !app.debug.frames.is_empty()
            && app
                .debug
                .exception_info
                .as_ref()
                .is_some_and(|i| i.details.len() == 3));
        view.update(cx, |app, _| {
            app.send(json!({
                "type": "command", "id": "inline.finishInfo", "args":[]
            }))
        });
        wait_for!(|app: &Workbench, _: &App| app
            .repl
            .output()
            .iter()
            .any(|line| line.text.contains("Exception requests drained")));
        view.read_with(cx, |app, _| {
            let info = app.debug.exception_info.as_ref().unwrap();
            assert_eq!(info.exception_id.as_deref(), Some("QueryError"));
            assert_eq!(info.break_mode.as_deref(), Some("userUnhandled"));
            assert_eq!(info.details[2].depth, 2);
            assert!(
                info.details[0]
                    .stack_trace
                    .as_ref()
                    .unwrap()
                    .contains("query.ts")
            );
        });
        draw(cx, "exception-info");
        key(cx, "shift-f5");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                && app.debug.exception_info.is_none()
        );
        println!(
            "Verified exception messages, nested causes, stack traces and stale reply isolation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_EXCEPTION_FILTERS_PROBE").is_some() {
        use super::debug::DebugInput;
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(root.join(".vscode/launch.json"), json!({
            "configurations": [{
                "name":"Exceptions", "type":"inline", "request":"launch", "program":file,
                "exceptionCaps": {
                    "supportsExceptionFilterOptions":true,
                    "exceptionBreakpointFilters":[
                        {"filter":"raised", "label":"Raised Exceptions", "supportsCondition":true,
                            "conditionDescription":"Exception class"},
                        {"filter":"uncaught", "label":"Uncaught Exceptions", "default":true}
                    ]
                }
            }]
        }).to_string()).unwrap();
        for restart in [false, true] {
            key(cx, "f5");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app.choices.iter().any(|item| item.title == "Exceptions"));
            key(cx, "enter");
            wait_for!(
                |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Running
                    && app.debug.exceptions.len() == 2
                    && app.debug.exceptions[1].verified == Some(true)
            );
            if !restart {
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        assert!(!app.debug.exceptions[0].enabled);
                        assert!(!app.debug.exceptions[1].supports_condition);
                        app.edit_exception(0, false, w, cx);
                    })
                    .unwrap();
                wait_for!(|app: &Workbench, _: &App| app.debug.exceptions[0].verified == Some(true));
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        app.edit_exception(0, true, w, cx);
                        assert!(matches!(
                            app.picker,
                            Some(Picker::Debug(DebugInput::Exception(_)))
                        ));
                        assert_eq!(app.picker.as_ref().unwrap().prompt(), "Exception class");
                        app.query
                            .update(cx, |q, cx| q.set_value("TypeError", w, cx));
                    })
                    .unwrap();
                key(cx, "enter");
            }
            wait_for!(
                |app: &Workbench, _: &App| app.debug.exceptions[0].verified == Some(true)
                    && app.debug.exceptions[0].condition.as_deref() == Some("TypeError")
            );
            view.update(cx, |app, _| app.send(json!({
                "type":"command", "id":"inline.loaded", "args":["raiseException", {"name":"TypeError"}]
            })));
            wait_for!(
                |app: &Workbench, _: &App| app.debug.reason.as_deref() == Some("exception")
                    && !app.debug.frames.is_empty()
            );
            if !restart {
                draw(cx, "exception-filters");
            }
            key(cx, "shift-f5");
            wait_for!(
                |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                    && app
                        .debug
                        .exceptions
                        .iter()
                        .all(|filter| filter.verified.is_none())
                    && app
                        .debug
                        .exceptions
                        .iter()
                        .any(|filter| filter.condition.is_some())
                    && app.debug.exception_settings.len() == 1
            );
        }
        println!("Verified native exception filters, conditional stops and relaunch.");
        return;
    }
    let frame_control = std::env::var_os("CODE_GPUI_FRAME_CONTROL_PROBE").is_some();
    let cursor_control = std::env::var_os("CODE_GPUI_DEBUG_CURSOR_PROBE").is_some();
    let reverse_control = std::env::var_os("CODE_GPUI_DEBUG_REVERSE_PROBE").is_some();
    if frame_control
        || cursor_control
        || reverse_control
        || std::env::var_os("CODE_GPUI_THREADS_PROBE").is_some()
    {
        use host::debug::Status;
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/launch.json"),
            json!({
                "configurations":[{"name":"Thread demo","type":"threaded","request":"launch",
                    "frameControl":frame_control,"frameEvents":frame_control,"paged":frame_control,
                    "jump":cursor_control, "cursorEvents":cursor_control,
                    "reverse":reverse_control, "reverseEvents":reverse_control,
                    "cursor":cursor_control.then(||root.join("notes.txt"))}]
            })
            .to_string(),
        )
        .unwrap();
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|item| item.title == "Thread demo"));
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == Status::Running
                && app.debug.single_thread
                && app.debug.threads.len() == 2
        );
        view.read_with(cx, |app, _| {
            app.send(json!({
                "type":"command","id":"threaded.event",
                "args":["stopped",{"threadId":0,"reason":"breakpoint","allThreadsStopped":true}]
            }))
        });
        let paused = |app: &Workbench, id, name: &str| {
            app.debug.status == Status::Paused
                && app.debug.thread_id == Some(id)
                && app
                    .debug
                    .frames
                    .first()
                    .is_some_and(|f| f.name == format!("{name} frame 0"))
                && app
                    .debug
                    .variables
                    .get(&31)
                    .is_some_and(|vars| vars[0].value == name)
        };
        wait_for!(|app: &Workbench, _: &App| paused(app, 0, "Main")
            && app.debug.threads.iter().all(|t| t.paused));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("debug.nextThread"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker"));
        if frame_control || cursor_control || reverse_control {
            let command = |cx: &mut gpui::AsyncApp, id| {
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                    .unwrap();
            };
            if reverse_control {
                wait_for!(|app: &Workbench, _: &App| app.debug.can_reverse());
                draw(cx, "debug-reverse");
                command(cx, "debug.stepBack");
                wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker")
                    && app.debug.reason.as_deref() == Some("step")
                    && app
                        .repl
                        .output()
                        .iter()
                        .any(|line| line == "Stepped back on 7")
                    && app.debug.threads.iter().all(|t| t.paused));
                command(cx, "debug.reverseContinue");
                wait_for!(
                    |app: &Workbench, _: &App| app.debug.status == Status::Running
                        && !app.debug.can_reverse()
                        && !app.debug.threads.iter().any(|t| t.paused)
                );
                view.read_with(cx, |app, _| {
                    app.send(json!({
                        "type":"command", "id":"threaded.event",
                        "args":["capabilities",{"capabilities":{"supportsStepBack":false}}]
                    }))
                });
                wait_for!(|app: &Workbench, _: &App| !app.debug.supports_step_back);
                key(cx, "shift-f5");
                wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
                println!(
                    "Verified Step Back on the focused worker, Reverse Continue and capability changes."
                );
                return;
            }
            if cursor_control {
                wait_for!(|app: &Workbench, _: &App| app.debug.supports_jump);
                command(cx, "debug.jumpToCursor");
                wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                    && app
                        .choices
                        .iter()
                        .any(|item| item.title == "Second statement"));
                draw(cx, "debug-jump-target");
                key(cx, "down");
                key(cx, "enter");
                wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker")
                    && app.debug.reason.as_deref() == Some("goto")
                    && app
                        .repl
                        .output()
                        .iter()
                        .any(|line| line == "Jumped to target 0"));
                view.update(cx, |app, cx| {
                    let doc = app.tabs[app.active].doc().unwrap();
                    doc.editor.update(cx, |state, cx| {
                        let end = state.text().len();
                        state.set_selected_range_with_direction(end..end, false, cx);
                    });
                    assert_eq!(doc.current_selection(cx).1.line, 1);
                });
                command(cx, "debug.runToCursor");
                wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker")
                    && app.debug.reason.as_deref() == Some("cursor")
                    && app.debug.frames[0].line == 2
                    && app
                        .repl
                        .output()
                        .iter()
                        .any(|line| line.text.contains("Breakpoints: 2"))
                    && app
                        .repl
                        .output()
                        .iter()
                        .any(|line| line.text.trim_end().ends_with("Breakpoints:"))
                    && app.debug.points.is_empty());
                draw(cx, "debug-run-to-cursor");
                key(cx, "shift-f5");
                wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle
                    && !app.debug.supports_jump);
                println!(
                    "Verified Jump to Cursor, target selection, Run to Cursor and temporary breakpoint cleanup."
                );
                return;
            }
            wait_for!(|app: &Workbench, _: &App| app.debug.more_frames
                && app.debug.supports_targets
                && app.debug.supports_restart);
            command(cx, "debug.callStackBottom");
            wait_for!(
                |app: &Workbench, _: &App| app.debug.selected == Some(51) && !app.debug.more_frames
            );
            draw(cx, "debug-stack-bottom");
            assert!(view.read_with(cx, |app, _| app.debug.scroll.offset().y < px(0.)));
            command(cx, "debug.callStackDown");
            wait_for!(|app: &Workbench, _: &App| app.debug.selected == Some(0));
            command(cx, "debug.stepIntoTarget");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
                && app.choices.iter().any(|item| item.title == "read()"));
            draw(cx, "debug-step-target");
            for ch in ["r", "e", "a", "d", "enter"] {
                key(cx, ch);
            }
            wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker")
                && app.debug.reason.as_deref() == Some("step")
                && app
                    .repl
                    .output()
                    .iter()
                    .any(|line| line == "Stepped into target 0"));
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    assert!(app.debug.restart_target(&app.debug.frames[1]).is_none());
                    let target = app.debug.restart_target(&app.debug.frames[0]).unwrap();
                    app.restart_debug_frame(&target, w, cx);
                })
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker")
                && app.debug.reason.as_deref() == Some("restart")
                && app
                    .repl
                    .output()
                    .iter()
                    .any(|line| line.text.contains("Restarted frame 0")));
            draw(cx, "debug-frame-control");
            key(cx, "shift-f5");
            wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle
                && !app.debug.supports_restart
                && !app.debug.supports_targets);
            println!(
                "Verified paged call stack navigation, Step Into Target, Restart Frame and cleanup."
            );
            return;
        }
        draw(cx, "debug-threads");
        key(cx, "f10");
        wait_for!(|app: &Workbench, _: &App| paused(app, 0, "Main")
            && app.debug.threads.iter().any(|t| t.id == 7 && !t.paused));
        let control = |cx: &mut gpui::AsyncApp, action| {
            view.read_with(cx, |app, _| {
                app.debug_thread_action(action, 7, app.debug.thread_revision)
            });
        };
        control(cx, "pauseThread");
        wait_for!(|app: &Workbench, _: &App| paused(app, 7, "Worker"));
        control(cx, "continueThread");
        wait_for!(|app: &Workbench, _: &App| paused(app, 0, "Main"));
        key(cx, "f5");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == Status::Running
                && app.debug.threads.iter().all(|t| !t.paused)
                && app.debug.frames.is_empty()
        );
        key(cx, "shift-f5");
        wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle
            && app.debug.threads.is_empty());
        println!(
            "Verified DAP thread selection, stack and scope isolation, single-thread step, pause, continue and cleanup."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LOADED_SOURCES_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/launch.json"),
            json!({
                "configurations": [{
                    "name":"Runtime", "type":"inline", "request":"launch", "program":file,
                    "loadedSources":true
                }]
            })
            .to_string(),
        )
        .unwrap();
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|item| item.title == "Runtime"));
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Running
                && app
                    .debug
                    .sessions
                    .first()
                    .is_some_and(|session| session.loaded_sources)
        );
        let browse = |cx: &mut gpui::AsyncApp| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.command(&Cmd("debug.loadedSources"), w, cx);
                })
                .unwrap();
        };
        browse(cx);
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.iter().any(|item| item.title == "runtime.js")
            && app.choices.iter().any(|item| item.title == "notes.txt"));
        draw(cx, "loaded-sources");
        for ch in ["r", "u", "n", "t", "i", "m", "e", "enter"] {
            key(cx, ch);
        }
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Virtual(doc))
            if !doc.writable && doc.language == "javascript" && doc.title == "runtime.js"
            && doc.text.contains("const answer") && doc.debug_session == app.debug.session_id)
        );
        assert!(view.read_with(cx, |app, _| app.debug.frames.is_empty()));
        browse(cx);
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.iter().any(|item| item.title == "notes.txt"));
        for ch in ["n", "o", "t", "e", "s", "enter"] {
            key(cx, ch);
        }
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(file.as_path()));
        key(cx, "shift-f5");
        // The source stays for reading, as nothing says to close it.
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                && app
                    .tabs
                    .iter()
                    .any(|tab| matches!(tab, Tab::Virtual(doc) if doc.debug_session.is_some()))
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "abc 😀  \n");
        println!(
            "Verified Loaded Sources picker, read-only runtime scripts, local navigation and cleanup."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_PRESENTATION_PROBE").is_some() {
        use super::debug::Toolbar;
        use host::debug::Status;
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(root.join(".vscode/launch.json"),
            json!({"configurations":[{"name":"Server","type":"inline","request":"launch","program":file}]}).to_string()).unwrap();
        let top = |a: &Workbench, title: &str| {
            a.picker.is_some() && a.choices.first().is_some_and(|i| i.title == title)
        };
        let start = |cx: &mut gpui::AsyncApp, name: &str, options: Value| {
            view.read_with(cx,|a,_| a.send(json!({"type":"command","id":"inline.startChild","args":[name,false,false,options]})));
        };
        let stop = |cx: &mut gpui::AsyncApp| {
            view.read_with(cx,|a,_| a.send(json!({"type":"command","id":"inline.loaded","args":["stopWithInfo",{"event":{"reason":"breakpoint","threadId":17}}]})));
        };
        key(cx, "ctrl-f5");
        wait_for!(|a: &Workbench, _: &App| top(a, "Server"));
        key(cx, "enter");
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Running
            && a.debug.active_session().is_some_and(|s| s.no_debug));
        view.read_with(cx, |a, _| {
            assert_eq!(a.debug_toolbar_location(), Toolbar::Floating);
            assert!(
                !a.debug.color_status() && a.debug_status_item() && a.sidebar != Sidebar::Debug
            );
        });
        draw(cx, "debug-run");
        drag(cx, 510., 51., 355., 110.);
        view.read_with(cx, |a, _| assert!(a.debug.toolbar_position.is_some()));
        key(cx, "shift-f5");
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Idle);
        start(
            cx,
            "Launcher",
            json!({"suppressDebugView":true,"suppressDebugToolbar":true,"suppressDebugStatusbar":true}),
        );
        wait_for!(|a: &Workbench, _: &App| top(a, "Launcher"));
        key(cx, "enter");
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Running);
        stop(cx);
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Paused);
        view.read_with(cx, |a, _| {
            assert_eq!(a.debug_toolbar_location(), Toolbar::Hidden);
            assert!(!a.debug.color_status() && a.sidebar != Sidebar::Debug);
        });
        start(cx, "Worker", json!({"compact":true}));
        wait_for!(|a: &Workbench, _: &App| top(a, "Worker"));
        key(cx, "enter");
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Running
            && a.debug.sessions.len() == 2
            && a.debug.name == "Worker");
        stop(cx);
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Paused
            && a.sidebar == Sidebar::Debug
            && !a.debug.frames.is_empty());
        view.read_with(cx, |a, _| {
            assert!(a.debug.color_status());
            assert_eq!(a.debug_toolbar_location(), Toolbar::Floating);
            assert_eq!(a.debug.session_rows()[0].members.len(), 2);
        });
        draw(cx, "debug-compact");
        for (mode, expected) in [
            ("docked", Toolbar::Docked),
            ("commandCenter", Toolbar::CommandCenter),
            ("hidden", Toolbar::Hidden),
        ] {
            view.update(cx, |a, cx| {
                a.settings.workspace =
                    json!({"debug.toolBarLocation":mode,"debug.showInStatusBar":"never"});
                assert_eq!(a.debug_toolbar_location(), expected);
                assert!(!a.debug_status_item());
                cx.notify();
            });
            draw(cx, &format!("debug-{mode}"));
        }
        view.downgrade()
            .update_in(cx, |a, w, cx| a.debug_action("stopAll", w, cx))
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| a.debug.status == Status::Idle);
        println!(
            "Verified Run Without Debugging, toolbar drag and placement, suppressed wrapper, compact child, breakpoint reveal and status color."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_SOURCE_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, cx| {
            app.write_preference(false, "debug.closeReadonlyTabsOnEnd", json!(true), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        let target = |name: &str| {
            json!({
                "name":name, "type":"inline", "request":"launch", "program":file,
                "watchFrames":true, "virtualSources":true, "generatedStop":true,
                "exceptionCaps":{"supportsConditionalBreakpoints":true},
            })
        };
        fs::create_dir_all(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/launch.json"),
            json!({
                "configurations":[target("Front"),target("Back")],
                "compounds":[{"name":"Pair","configurations":["Front","Back"]}],
            })
            .to_string(),
        )
        .unwrap();
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.iter().any(|item| item.title == "Pair"));
        for ch in ["p", "a", "i", "r", "enter"] {
            key(cx, ch);
        }
        let source = |app: &Workbench, cx: &App, language: &str, column: usize| {
            matches!(app.tabs.get(app.active), Some(Tab::Virtual(doc))
                if !doc.writable && !doc.dirty() && doc.debug_session.is_some()
                    && doc.debug_session == app.debug.session_id && doc.language == language
                    && doc.editor.read(cx).value() == doc.text
                    && document::selections(doc.editor.read(cx)).0.1 == Pos { line:1, character:column })
        };
        wait_for!(|app: &Workbench, cx: &App| app.debug.sessions.len() == 2
            && source(app, cx, "javascript", 6));
        let front = view.read_with(cx, |app, _| app.tabs[app.active].tab_id());
        key(cx, "x");
        view.read_with(cx, |app, cx| assert!(source(app, cx, "javascript", 6)));
        let bound = |app: &Workbench, line| {
            app.debug.points.is_empty()
                && app.debug.generated.len() == 1
                && app.debug.generated.iter().any(|p| {
                    Some(&p.session) == app.debug.session_id.as_ref()
                        && p.binding.line == line
                        && p.binding.verified == Some(true)
                })
        };
        key(cx, "f9");
        wait_for!(|app: &Workbench, _: &App| bound(app, 2));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("debug.condition"), w, cx))
            .unwrap();
        draw(cx, "");
        key(cx, "x");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| bound(app, 2)
            && app.debug.generated[0].binding.condition.as_deref() == Some("x"));
        let pause = view.read_with(cx, |app, _| app.debug.context.clone());
        key(cx, "f5");
        wait_for!(|app: &Workbench, cx: &App| app.debug.context != pause
            && app.debug.context.is_some()
            && app.debug.reason.as_deref() == Some("breakpoint")
            && matches!(app.tabs.get(app.active),Some(Tab::Virtual(doc)) if doc.version > 1)
            && source(app, cx, "javascript", 6));
        key(cx, "f9");
        wait_for!(|app: &Workbench, _: &App| app.debug.generated.is_empty());
        draw(cx, "");
        let pos = view.read_with(cx, |app, cx| {
            use gpui_kit::component::input::{GutterColumn, InputHitArea};
            let editor = app.tabs[app.active].editor().unwrap().read(cx);
            let row = editor.row_bounds(0).unwrap();
            (0..100)
                .map(|x| gpui::point(row.origin.x + px(x as f32), row.center().y))
                .find(|p| {
                    matches!(
                        editor.hit_test(*p).map(|hit| hit.area),
                        Some(InputHitArea::Gutter {
                            column: Some(GutterColumn::Icons),
                            ..
                        })
                    )
                })
                .expect("generated breakpoint icon lane")
        });
        click(cx, f32::from(pos.x), f32::from(pos.y));
        wait_for!(|app: &Workbench, _: &App| bound(app, 1));
        draw(cx, "debug-generated-breakpoint");
        view.read_with(cx, |app, _| app.select_debug_frame(1));
        wait_for!(|app: &Workbench, cx: &App| source(app, cx, "python", 1));
        view.read_with(cx, |app, cx| {
            assert_eq!(app.tabs[app.active].title(), "generated.py");
            let local = app.tabs[app.index(&file).unwrap()].doc().unwrap();
            assert_eq!(local.editor.read(cx).value().as_ref(), "abc 😀  \n");
            assert!(!local.dirty());
        });
        draw(cx, "debug-source");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("debug.nextSession"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, cx: &App| app.debug.name == "Back"
            && source(app, cx, "javascript", 6)
            && app.tabs[app.active].tab_id() != front
            && app.debug.generated.is_empty());
        key(cx, "shift-f5");
        wait_for!(|app: &Workbench, cx: &App| app.debug.sessions.len() == 1
            && app.debug.name == "Front"
            && source(app, cx, "python", 1));
        view.read_with(cx, |app, _| app.select_debug_frame(0));
        wait_for!(|app: &Workbench, cx: &App| source(app, cx, "javascript", 6)
            && app.tabs[app.active].tab_id() == front
            && bound(app, 1));
        key(cx, "shift-f5");
        wait_for!(
            |app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle
                && app.debug.generated.is_empty()
                && app.debug.points.is_empty()
                && !app
                    .tabs
                    .iter()
                    .any(|tab| matches!(tab, Tab::Virtual(doc) if doc.debug_session.is_some()))
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "abc 😀  \n");
        println!(
            "Verified generated breakpoints via F9, conditions and gutter clicks, a breakpoint pause, session isolation and source tab cleanup."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_COMPOUND_PROBE").is_some() {
        use host::debug::Status;
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug");
        fs::create_dir_all(root.join(".vscode")).unwrap();
        let program = root.join("demo.counter");
        fs::copy(sample.join("demo.counter"), &program).unwrap();
        let target = |name: &str, value: i64| {
            json!({
                "type":"counter", "request":"launch", "name":name, "program":program,
                "initialValue":value, "stopOnEntry":true,
            })
        };
        fs::write(
            root.join(".vscode/launch.json"),
            json!({
                "configurations": [target("Frontend", 0), target("Backend", 10)],
                "compounds": [{"name":"Pair","configurations":["Frontend","Backend"],"stopAll":true}],
            }).to_string(),
        ).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.toast = None;
                app.open_file(&program, None, w, cx);
            })
            .unwrap();
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
            && app.choices.iter().any(|item| item.title == "Pair"));
        for ch in ["p", "a", "i", "r", "enter"] {
            key(cx, ch);
        }
        let paused = |app: &Workbench, name: &str, count: &str| {
            app.debug.sessions.len() == 2
                && app
                    .debug
                    .sessions
                    .iter()
                    .all(|s| s.status == Status::Paused)
                && app.debug.name == name
                && app
                    .debug
                    .variables
                    .get(&1)
                    .and_then(|items| items.first())
                    .is_some_and(|v| v.name == "count" && v.value == count)
        };
        let switch = |cx: &mut gpui::AsyncApp| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.command(&Cmd("debug.nextSession"), w, cx);
                })
                .unwrap();
        };
        wait_for!(|app: &Workbench, _: &App| paused(app, "Frontend", "0"));
        key(cx, "f10");
        wait_for!(|app: &Workbench, _: &App| paused(app, "Frontend", "2"));
        switch(cx);
        wait_for!(|app: &Workbench, _: &App| paused(app, "Backend", "10"));
        key(cx, "f10");
        wait_for!(|app: &Workbench, _: &App| paused(app, "Backend", "12"));
        draw(cx, "compound-debug");
        switch(cx);
        wait_for!(|app: &Workbench, _: &App| paused(app, "Frontend", "2"));
        key(cx, "shift-f5");
        wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle
            && app.debug.sessions.is_empty());
        println!(
            "Verified parallel DAP sessions, focus switching, independent stepping and compound stopAll."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_DEBUG_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        super::debug_smoke::exercise(handle, &view, &root, cx).await;
        println!(
            "Verified DAP configuration, task approvals, breakpoints, stepping, Watch, Set Value and evaluation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_EDITOR_ACTIONS_PROBE").is_some() {
        wait_for!(|app: &Workbench, cx: &App| app.editor_title_actions(500., 0, cx).len() == 2);
        view.update(cx, |app, cx| {
            let buttons = app.editor_title_actions(500., 0, cx);
            assert!(buttons[0].tooltip.starts_with("Inspect ("));
            assert_eq!(buttons[1].tooltip, "Inspect Selection");
            assert!(!buttons[1].enabled);
            assert!(app.editor_title_actions(190., 0, cx).is_empty());
            app.set_preference(
                true,
                "workbench.productIconTheme",
                json!("smoke-product"),
                cx,
            );
        });
        let themed = icons::codicon('\u{ea82}').unwrap();
        wait_for!(|app: &Workbench, cx: &App| app
            .editor_title_actions(500., 0, cx)
            .first()
            .is_some_and(
                |action| matches!(&action.art, menus::TitleArt::Glyph(svg) if *svg == themed)
            ));
        draw(cx, "editor-title-actions");
        // Rightmost commands are New, Split and More. Exercise both
        // extension buttons with pointer input on the tab strip.
        click(cx, 1084., 52.);
        click(cx, 1058., 52.);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["inspect","notes.txt",1]"#)));
        view.update(cx, |app, cx| {
            assert!(!app.output.iter().any(|s| s.contains(r#"["selection","#)));
            app.set_selection(
                app.active,
                Pos::default(),
                Pos {
                    line: 0,
                    character: 3,
                },
                cx,
            );
        });
        wait_for!(|app: &Workbench, cx: &App| app
            .editor_title_actions(500., 0, cx)
            .get(1)
            .is_some_and(|action| action.enabled));
        click(cx, 1084., 52.);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["selection","notes.txt",1]"#)));
        view.read_with(cx, |app, _| app.execute("actions.hide"));
        wait_for!(
            |app: &Workbench, cx: &App| matches!(app.editor_title_actions(500., 0, cx).as_slice(), [only] if !only.enabled)
        );
        view.read_with(cx, |app, _| app.execute("actions.enable"));
        wait_for!(|app: &Workbench, cx: &App| app
            .editor_title_actions(500., 0, cx)
            .last()
            .is_some_and(|button| matches!(button.art, menus::TitleArt::Images(_))));
        click(cx, 1084., 52.);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["art","notes.txt",1]"#)));
        println!(
            "Verified editor title icons, shortcuts, theme override, pointer activation, selection and live visibility."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TAB_CONTEXT_PROBE").is_some() {
        let other = root.join("Cargo.toml");
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&other, None, w, cx));
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.has_tab_contributions());
        draw(cx, "tab-context-inactive");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.index(&file).unwrap();
                assert_ne!(ix, app.active);
                app.open_tab_menu(ix, w.mouse_position(), w, cx);
            })
            .unwrap();
        let expected = json!({"uri":file,"group":1,"slot":0,"active":other});
        wait_for!(
            |app: &Workbench, _: &App| app
                .output
                .iter()
                .any(|s| serde_json::from_str::<Value>(s).ok().as_ref() == Some(&expected))
        );
        view.read_with(cx, |app, _| {
            assert_eq!(app.active_path(), Some(other.as_path()))
        });
        println!(
            "Verified inactive editor tab submenu, clicked URI and group arguments without changing focus."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RESOURCE_LABEL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let left = "bundle://north/one/readme";
        let right = "bundle://south/two/readme";
        let labels = |app: &Workbench, prefix: &str, suffix: &str| {
            app.menu_uri() == Some(right)
                && [(left, "north/one"), (right, "south/two")]
                    .into_iter()
                    .all(|(uri, folder)| {
                        app.virtual_editor(uri).is_some_and(|doc| {
                            doc.title == format!("readme.{suffix}")
                                && doc.path_label() == format!("{prefix}/{folder}/readme.{suffix}")
                                && doc.description.as_ref()
                                    == Some(&format!("{prefix}/{folder}.{suffix}"))
                        })
                    })
        };
        view.read_with(cx, |app, _| app.execute("test.labelsPair"));
        wait_for!(|app: &Workbench, _: &App| labels(app, "Static", "base"));
        let editors = view.read_with(cx, |app, _| {
            app.execute("test.labelsInstall");
            [left, right].map(|uri| app.virtual_editor(uri).unwrap().editor.clone())
        });
        wait_for!(|app: &Workbench, _: &App| labels(app, "Workspace", "live"));
        draw(cx, "virtual-resource-labels");
        view.read_with(cx, |app, _| app.execute("test.labelsInspect"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#""readme.live","readme.live""#)
                && line.contains(r#""selected":"Con""#)));
        view.read_with(cx, |app, _| app.execute("test.labelsRemove"));
        wait_for!(|app: &Workbench, _: &App| labels(app, "Static", "base"));
        view.read_with(cx, |app, _| {
            for (uri, editor) in [left, right].into_iter().zip(editors) {
                let doc = app.virtual_editor(uri).unwrap();
                assert_eq!(doc.editor, editor);
                assert_eq!(doc.version, 1);
            }
        });
        println!(
            "Verified resource label updates and disposal in active and background virtual tabs."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_VIRTUAL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let original = fs::read(&file).unwrap();
        view.read_with(cx, |app, _| app.execute("test.virtual"));
        let uri = "snapshot://project/notes.txt?ref%3Dmain#v1";
        wait_for!(|app: &Workbench, cx: &App| app.groups.len() == 2
            && app.menu_uri() == Some(uri)
            && app.editor_title_actions(500., 0, cx).len() == 1
            && app
                .output
                .iter()
                .any(|line| line.contains(r#""selected":"😀""#)));
        draw(cx, "virtual-editor");
        key(cx, "x");
        key(cx, "cmd-s");
        view.read_with(cx, |app, cx| {
            assert!(app.active_path().is_none());
            assert!(app.groups.is_preview(app.active));
            assert_eq!(
                app.virtual_editor(uri)
                    .unwrap()
                    .editor
                    .read(cx)
                    .value()
                    .as_str(),
                "Published 😀\nOriginal text"
            );
            app.execute("test.virtualChange");
        });
        wait_for!(|app: &Workbench, cx: &App| app
            .virtual_editor(uri)
            .is_some_and(
                |doc| doc.version == 2 && doc.editor.read(cx).value().contains("Revised text")
            ));
        view.read_with(cx, |app, _| app.execute("test.virtualSelect"));
        wait_for!(
            |app: &Workbench, cx: &App| app.virtual_editor(uri).is_some_and(|doc| doc
                .editor
                .read(cx)
                .selected_range()
                .len()
                == 7)
        );
        view.read_with(cx, |app, _| app.execute("test.inspectSnapshot"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#""selected":"Revised""#)));
        key(cx, "cmd-w");
        wait_for!(
            |app: &Workbench, _: &App| app.tabs.len() == 1 && app.active_path() == Some(&file)
        );
        assert_eq!(fs::read(&file).unwrap(), original);
        view.read_with(cx, |app, _| app.execute("test.openScratch"));
        let uri = "scratch://project/notes.txt?ref%3Dmain#v1";
        wait_for!(|app: &Workbench, _: &App| app.menu_uri() == Some(uri)
            && app.virtual_editor(uri).is_some_and(|d| d.writable));
        view.read_with(cx, |app, _| app.execute("test.scratchEdit"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#""applied":true,"saved":true"#)));
        view.read_with(cx, |app, _| {
            let doc = app.virtual_editor(uri).unwrap();
            assert_eq!(doc.text.as_str(), "Hello there\nWorld!");
            assert!(!doc.dirty() && !app.groups.is_preview(app.active));
        });
        key(cx, "cmd-a");
        key(cx, "x");
        wait_for!(|app: &Workbench, _: &App| app
            .virtual_editor(uri)
            .is_some_and(|d| d.dirty() && d.text.as_str() == "x"));
        draw(cx, "writable-provider");
        key(cx, "cmd-s");
        wait_for!(|app: &Workbench, _: &App| app.virtual_editor(uri).is_some_and(|d| !d.dirty()));
        view.read_with(cx, |app, _| app.execute("test.scratchInfo"));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#""hex":"feff0078","writes":2,"saves":2"#)));
        view.read_with(cx, |app, _| app.execute("test.scratchExternal"));
        wait_for!(
            |app: &Workbench, _: &App| app
                .virtual_editor(uri)
                .is_some_and(|d| d.text.as_str() == "External" && !d.dirty())
        );
        key(cx, "cmd-w");
        wait_for!(
            |app: &Workbench, _: &App| app.tabs.len() == 1 && app.active_path() == Some(&file)
        );
        assert_eq!(fs::read(&file).unwrap(), original);
        println!(
            "Verified read-only snapshots and writable providers, editor and workspace edits, native typing, save, UTF-16, reload and local file isolation."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_STATUS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("gpui.inspectDocument"));
        wait_for!(|app: &Workbench, _: &App| app.status.len() == 3);
        let (error, warning) = view.read_with(cx, |app, cx| {
            let first = &app.status[0];
            assert_eq!(first.entry.priority, 101.25);
            assert!(!first.entry.left && app.status[1].entry.left && !app.status[2].entry.left);
            assert_eq!(first.glyphs.len(), 2);
            let bg = |item: &StatusItem| {
                theme::status::style(
                    cx,
                    theme::palette(cx),
                    None,
                    item.entry.background.as_deref(),
                )
                .background
            };
            (bg(first), bg(&app.status[1]))
        });
        draw(cx, "status-items");
        // Locate the actual item in the rendered window, independently of
        // display density or the font metrics of the editor indicators.
        let x = handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let frame = w.render_to_image().unwrap();
                let scale = w.scale_factor();
                let y = frame.height() - (3. * scale) as u32;
                let xs = |color: u32| {
                    (0..frame.width())
                        .filter_map(|x| {
                            let [r, g, b, _] = frame.get_pixel(x, y).0;
                            (u32::from_be_bytes([0, r, g, b]) == color).then_some(x as f32 / scale)
                        })
                        .collect::<Vec<_>>()
                };
                let red = xs(error);
                let amber = xs(warning);
                assert!(red.len() > 20 && amber.len() > 20, "missing item colors");
                assert!(
                    amber[0] < 300.
                        && red[0] > 400.
                        && red[0] < 1000.
                        && *amber.last().unwrap() > 1080.
                );
                (red[0] + red.last().unwrap()) / 2.
            })
            .unwrap();
        click(cx, x, 749.);
        wait_for!(|app: &Workbench, _: &App| app.status.len() == 1
            && app.status[0].entry.text == "Confirmed");
        println!(
            "Verified left and right status placement, inline icons, colored items, click arguments and disposal."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_CONTRIBUTED_ICONS_PROBE").is_some() {
        let select = |cx: &mut gpui::AsyncApp, id: &str| {
            view.update(cx, |app, cx| {
                app.set_preference(true, "workbench.productIconTheme", json!(id), cx)
            })
        };
        let add = icons::codicon('\u{ea60}').unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("gpui.inspectDocument"));
        let history = icons::codicon('\u{ea82}').unwrap();
        wait_for!(|app: &Workbench, _: &App| {
            app
            .status
            .iter()
            .any(|item| item.entry.parts.iter().any(|part| matches!(part, host::StatusPart::Icon {icon_id,..} if icon_id == "probe-alias")))
        });
        select(cx, "Default");
        wait_for!(
            |app: &Workbench, _: &App| app.product_icons.lookup("probe-alias")
                == Some(add.as_slice())
        );
        draw(cx, "contributed-icons");
        select(cx, "smoke-product");
        wait_for!(
            |app: &Workbench, _: &App| app.product_icons.lookup("probe-alias")
                == Some(history.as_slice())
        );
        draw(cx, "contributed-icons-themed");
        select(cx, "Default");
        wait_for!(
            |app: &Workbench, _: &App| app.product_icons.lookup("probe-alias")
                == Some(add.as_slice())
        );
        println!("Verified contributed status icon, alias resolution, theme override and reset.");
        return;
    }
    if std::env::var_os("CODE_GPUI_PRODUCT_ICONS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, cx| {
            app.set_preference(true, "workbench.productIconTheme", json!("Default"), cx)
        });
        let open = |cx: &mut gpui::AsyncApp| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    assert!(
                        app.settings
                            .workspace
                            .get("workbench.productIconTheme")
                            .is_some()
                    );
                    app.command(&Cmd("workbench.action.selectProductIconTheme"), w, cx);
                })
                .unwrap();
        };
        let icon_pixels = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    let scale = w.scale_factor();
                    let frame = w.render_to_image().unwrap();
                    let mut areas = [vec![], vec![], vec![]];
                    for (x, y, pixel) in frame.enumerate_pixels() {
                        let (x, y) = (x as f32 / scale, y as f32 / scale);
                        if (10.0..38.0).contains(&x) && (45.0..73.0).contains(&y) {
                            areas[0].push(pixel.0);
                        } else if (168.0..194.0).contains(&x) && (35.0..69.0).contains(&y) {
                            areas[1].push(pixel.0);
                        } else if (42.0..65.0).contains(&x) && y > 739.0 {
                            areas[2].push(pixel.0);
                        }
                    }
                    areas
                })
                .unwrap()
        };
        let before = icon_pixels(cx);
        open(cx);
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|item| item.title == "Vector Icons"));
        for ch in ["v", "e", "c", "enter"] {
            key(cx, ch);
        }
        wait_for!(|app: &Workbench, _: &App| app.product_icons.lookup("files").is_some());
        draw(cx, "product-icons");
        let selected = icon_pixels(cx);
        for (i, surface) in ["Explorer", "toolbar", "status bar"]
            .into_iter()
            .enumerate()
        {
            assert!(
                before[i]
                    .iter()
                    .zip(&selected[i])
                    .filter(|(a, b)| a != b)
                    .count()
                    > 15,
                "{surface} glyph did not change"
            );
        }
        assert_eq!(
            settings::Settings::load(&workspace::Project::single(root.clone()), true)
                .unwrap()
                .workspace["workbench.productIconTheme"],
            "smoke-product"
        );
        open(cx);
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .get(app.selected)
            .is_some_and(|item| item.title == "Vector Icons"));
        key(cx, "up");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.product_icons.lookup("files").is_none());
        assert!(before == icon_pixels(cx), "Product icons did not reset");
        println!(
            "Verified product icon picker, native activity bar glyphs, persistence and reset."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SETI_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("workbench.action.selectIconTheme"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|item| item.title == "Seti (Visual Studio Code)"));
        for ch in ["s", "e", "t", "i", "enter"] {
            key(cx, ch);
        }
        wait_for!(
            |app: &Workbench, _: &App| app.active_file_icons() == Some("vs-seti")
                && app.file_icons.is_ready()
        );
        for _ in 0..30 {
            draw(cx, "");
            let frame = handle
                .update(cx, |_, w, _| w.render_to_image().unwrap())
                .unwrap();
            let painted =
                |rgb: [u8; 3]| frame.pixels().filter(|p| p.0[..3] == rgb).take(4).count() == 4;
            if painted([203, 203, 65]) && painted([109, 128, 134]) {
                draw(cx, "seti-icons");
                println!(
                    "Verified the localized Seti theme picker and rendered JavaScript and Rust WOFF glyph colors."
                );
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        draw(cx, "seti-icons");
        panic!("Seti font glyph colors missing from Explorer");
    }
    if std::env::var_os("CODE_GPUI_FILE_EVENTS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let old = root.join("notes.txt");
        let new = root.join("moved.txt");
        let refs = root.join("refs.txt");
        fs::write(&refs, "refs").unwrap();
        view.read_with(cx, |app, _| app.execute("test.participants"));
        wait_for!(|app: &Workbench, _: &App| app.output.iter().any(|s| s.contains("listening")));
        let rename = |cx: &mut gpui::AsyncApp| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.edit_entry(old.clone(), false, true, w, cx)
                })
                .unwrap();
            for ch in ["m", "o", "v", "e", "d", "enter"] {
                key(cx, ch);
            }
        };
        let reviewing = |app: &Workbench, _: &App| {
            matches!(app.picker, Some(Picker::Extension { .. }))
                && app
                    .choices
                    .iter()
                    .any(|c| c.title == "Apply Additional Edits")
        };
        rename(cx);
        wait_for!(reviewing);
        draw(cx, "file-operation-review");
        assert!(old.is_file() && !new.exists());
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|c| c.title.starts_with("refs.txt:1:1")));
        key(cx, "escape");
        wait_for!(reviewing);
        key(cx, "escape");
        wait_for!(|app: &Workbench, _: &App| !app.explorer.is_pending());
        assert!(old.is_file() && !new.exists());
        rename(cx);
        wait_for!(reviewing);
        fs::write(&refs, "fresh").unwrap();
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains("A document changed")));
        assert!(old.is_file() && !new.exists());
        rename(cx);
        wait_for!(reviewing);
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| app.index(&new).is_some() && app.index(&refs).is_some()
        );
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.index(&refs).unwrap()].doc().unwrap();
            assert_eq!(doc.text.as_str(), "renaming moved.txt\nfresh");
            assert!(doc.dirty());
        });
        assert!(new.is_file() && !old.exists());
        assert_eq!(fs::read_to_string(refs).unwrap(), "fresh");
        println!(
            "Verified pre-rename extension edits, inspection, cancellation, stale guard and native dirty tab."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RESOURCE_EDIT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let source = root.join("notes.txt");
        let moved = root.join("src/moved.txt");
        let created = root.join("generated.txt");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&source, None, w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
        key(cx, "x");
        let original = view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(doc.dirty());
            app.execute("test.resources");
            doc.text.to_string()
        });
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#""resourceEdit":true"#)));
        view.read_with(cx, |app, _| {
            assert!(
                app.output
                    .iter()
                    .any(|s| s.contains(r#"["rename moved.txt","create generated.txt"]"#))
            );
            assert_eq!(app.active_path(), Some(moved.as_path()));
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.text.as_str(), format!("pre post {original}"));
            let generated = app.tabs[app.index(&created).unwrap()].doc().unwrap();
            assert!(generated.dirty() && generated.saved.bom && generated.saved.crlf);
            assert_eq!(generated.text.as_str(), "😀 new base\n");
        });
        assert!(!source.exists());
        assert_eq!(fs::read_to_string(&moved).unwrap(), "abc 😀  \n");
        assert_eq!(fs::read_to_string(&created).unwrap(), "\u{feff}😀 base\r\n");
        draw(cx, "resource-edit");
        println!(
            "Verified ordered file operations, dirty rename, BOM creation, edit snapshots and extension notifications."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_FILE_DROP_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.drop-test"));
        let file = root.join("target.js");
        let source = root.join("notes.txt");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&file, None, w, cx));
            })
            .unwrap();
        draw(cx, "");
        let (x, y, row_y) = view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
            let point = editor.range_to_bounds(&(4..4)).unwrap().center();
            let row = app
                .workspace
                .rows()
                .iter()
                .position(|row| row.path == source)
                .unwrap();
            (
                f32::from(point.x),
                f32::from(point.y),
                103. + row as f32 * 22.,
            )
        });
        drag_with(
            cx,
            117.,
            row_y,
            x,
            y,
            gpui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        // The button below the text knows the other ways.
        let dropped = |app: &Workbench, _: &App| {
            app.has_choices(true)
                && app.tabs[app.active].doc().is_some_and(|doc| {
                    doc.text == "// dropped\n😀[2] notes.txt:97x" && doc.snippet.is_some()
                })
        };
        wait_for!(dropped);
        draw(cx, "file-drop");
        key(cx, "cmd-.");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. }))
                && app
                    .choices
                    .first()
                    .is_some_and(|choice| choice.title == "Insert file info")
        );
        key(cx, "escape");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
        key(cx, "escape");
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "😀x"));
        // Exercise the platform file-manager route independently of the
        // workbench drag type, including Shift changing during the drag.
        handle
            .update(cx, |_, w, cx| {
                use gpui::{ExternalPaths, FileDropEvent, PlatformInput, point};
                let position = point(px(x), px(y));
                w.draw(cx).clear(cx);
                w.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Entered {
                        position,
                        paths: ExternalPaths([source.clone()].into_iter().collect()),
                    }),
                    cx,
                );
            })
            .unwrap();
        handle
            .update(cx, |_, w, cx| {
                use gpui::{FileDropEvent, ModifiersChangedEvent, PlatformInput, point};
                let position = point(px(x), px(y));
                w.dispatch_event(
                    PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                        modifiers: gpui::Modifiers {
                            shift: true,
                            ..Default::default()
                        },
                        capslock: Default::default(),
                    }),
                    cx,
                );
                w.draw(cx).clear(cx);
                w.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Pending { position }),
                    cx,
                );

                w.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Submit { position }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::ModifiersChanged(ModifiersChangedEvent::default()),
                    cx,
                );
            })
            .unwrap();
        wait_for!(dropped);
        key(cx, "tab");
        let shift = gpui::Modifiers {
            shift: true,
            ..Default::default()
        };
        let set = |cx: &mut gpui::AsyncApp, name: &str, value: Value| {
            view.update(cx, |app, cx| {
                app.write_preference(false, name, value, cx).unwrap();
                app.apply_settings(cx);
            });
            draw(cx, "");
        };
        // Without the button.
        set(cx, "editor.dropIntoEditor.showDropSelector", json!("never"));
        let length = view.read_with(cx, |app, _| app.tabs[app.active].doc().unwrap().text.len());
        drag_with(cx, 117., row_y, x, y, shift);
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().is_some_and(|doc| {
                doc.text.len() > length && doc.text.matches("notes.txt:97").count() == 2
            })
        );
        assert!(!view.read_with(cx, |app, _| app.has_choices(true)));
        key(cx, "escape");
        // Shift does nothing special.
        set(cx, "editor.dropIntoEditor.enabled", json!(false));
        drag_with(cx, 117., row_y, x, y, shift);
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(source.as_path()));
        set(cx, "editor.dropIntoEditor.enabled", json!(true));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.index(&file).unwrap();
                app.activate(ix, w, cx);
            })
            .unwrap();
        draw(cx, "");
        drag(cx, 117., row_y, x, y);
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(source.as_path()));
        assert_eq!(fs::read_to_string(file).unwrap(), "😀x");
        println!(
            "Verified Explorer and platform file drops, Shift-drop at a UTF-16 position and native provider edits."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RENAME_SUGGESTIONS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.rename-names"));
        let file = root.join("rename.txt");
        fs::write(&file, "abc").unwrap();
        let rename = |cx: &mut gpui::AsyncApp| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    assert!(app.open_file(&file, Some(Pos::default()), w, cx));
                    app.focus_editor(w, cx);
                })
                .unwrap();
            key(cx, "f2");
        };
        let automatic = |app: &Workbench, _: &App| {
            app.rename_session().is_some()
                && app.choices.len() == 1
                && app.choices[0].title == "autoName"
                && app.selected == 1
        };
        let renamed = |app: &Workbench, text: &str| {
            app.picker.is_none()
                && app.tabs[app.active]
                    .doc()
                    .is_some_and(|doc| doc.text == text)
        };
        rename(cx);
        wait_for!(automatic);
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 3
            && app.choices[0].title == "manualName");
        key(cx, "down");
        view.read_with(cx, |app, _| assert_eq!(app.selected, 0));
        draw(cx, "rename-suggestions");
        for (id, chosen) in [
            ("focusNextRenameSuggestion", 1),
            ("focusPreviousRenameSuggestion", 0),
        ] {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                .unwrap();
            view.read_with(cx, |app, _| assert_eq!(app.selected, chosen, "{id}"));
        }
        key(cx, "up");
        key(cx, "x");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| renamed(app, "x"));
        rename(cx);
        wait_for!(automatic);
        key(cx, "escape");
        wait_for!(|app: &Workbench, _: &App| renamed(app, "x"));
        rename(cx);
        wait_for!(automatic);
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| renamed(app, "autoName"));
        rename(cx);
        wait_for!(|app: &Workbench, _: &App| app
            .picker
            .as_ref()
            .and_then(Picker::input)
            .is_some_and(|input| input.options.rename_session.is_some() && !input.options.busy));
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2
            && app.choices[0].title == "manualName");
        click(cx, 540., 120.);
        wait_for!(|app: &Workbench, _: &App| renamed(app, "manualName"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "abc");
        println!(
            "Verified automatic and manual rename suggestions, typed names, Escape, navigation and mouse acceptance."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_PASTE_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.paste-test"));
        let file = root.join("pair.js");
        fs::write(&file, "old").unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&file, None, w, cx));
                app.set_selection(
                    app.active,
                    Pos {
                        line: 0,
                        character: 3,
                    },
                    Pos::default(),
                    cx,
                );
            })
            .unwrap();
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("pasteAs"), w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. }))
                && app
                    .choices
                    .first()
                    .is_some_and(|choice| choice.title == "Insert linked pair")
        );
        draw(cx, "paste-as");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "// imported\nname = name;" && doc.snippet.is_some()));
        key(cx, "x");
        key(cx, "tab");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "// imported\nx = x;" && doc.snippet.is_none()));
        wait_for!(
            |app: &Workbench, _: &App| app.extension_paste.support.all.can_copy
                && app.extension_paste.support.all.plain
                && !app.extension_paste.support.builtin.ways.can_paste
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(!app.extension_paste.enabled);
                app.extension_paste.enabled = true;
                clipboard::put(gpui::ClipboardItem::new_string("auto".into()), cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        key(cx, "cmd-v");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "// imported\nx = x;automatic auto"));
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "// imported\nx = x;"));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                app.set_selection(
                    app.active,
                    Pos {
                        line: 1,
                        character: 0,
                    },
                    Pos {
                        line: 1,
                        character: 1,
                    },
                    cx,
                );
            })
            .unwrap();
        key(cx, "cmd-c");
        view.read_with(cx, |_, cx| {
            let item = clipboard::get(cx).unwrap();
            assert_eq!(item.text().as_deref(), Some("x"));
            assert!(clipboard::origin_of(&item).id.is_some());
        });
        key(cx, "cmd-v");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "// imported\nsource x = x;"));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("toggleExtensionPaste"), w, cx);
                assert!(!app.extension_paste.enabled);
                let image = gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    crate::registry::details::TEST_PNG.to_vec(),
                );
                clipboard::put(gpui::ClipboardItem::new_image(&image), cx);
                app.command(&Cmd("pasteAs"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .first()
            .is_some_and(|c| c.title == "Insert PNG details"));
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.contains("image.png / 137 / false")));
        assert_eq!(fs::read_to_string(file).unwrap(), "old");
        println!(
            "Verified Paste As, provider choice, lazy resolution, linked fields, automatic paste with undo, prepared copy data and PNG bytes."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SNIPPET_PLACEHOLDER_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let file = root.join("transform.js");
        fs::write(&file, "").unwrap();
        view.downgrade().update_in(cx, |app, window, cx| {
            assert!(app.open_file(&file, None, window, cx));
            app.focus_editor(window, cx);
            app.send(json!({"type":"command","id":"test.insertTemplate",
                "args":["${1|foo-bar,side-pane|} / ${1/(.*)/${1:/pascalcase}/} / ${1/(.*)/${1:/upcase}/} / ${2:note}$0"]
            }));
        }).unwrap();
        let choices = |app: &Workbench, _: &App| app.completion.menu().is_some_and(|m| m.choice);
        wait_for!(choices);
        key(cx, "down");
        key(cx, "enter");
        let note = |app: &Workbench, cx: &App, expected: &str| {
            app.tabs[app.active].doc().is_some_and(|doc| {
                doc.text.as_str() == expected
                    && doc.snippet.is_some()
                    && doc.editor.read(cx).selected_range() == (expected.len() - 4..expected.len())
            })
        };
        wait_for!(|app: &Workbench, cx: &App| note(
            app,
            cx,
            "side-pane / SidePane / SIDE-PANE / note"
        ));
        draw(cx, "snippet-placeholder-transform");
        key(cx, "shift-tab");
        wait_for!(choices);
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.editor.read(cx).selections().len(), 3);
            assert_eq!(app.completion.menu().unwrap().selected, Some(1));
        });
        key(cx, "escape");
        key(cx, "q");
        key(cx, "tab");
        wait_for!(|app: &Workbench, cx: &App| note(app, cx, "q / Q / Q / note"));
        key(cx, "tab");
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(doc.snippet.is_none());
            assert_eq!(doc.editor.read(cx).cursor(), doc.text.len());
        });
        key(cx, "cmd-z");
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().unwrap().text.as_str()
                == "q / q / q / note"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "");
        println!(
            "Verified transformed choices, reverse navigation, linked typing, final caret and single-step transform undo."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_WORKSPACE_SNIPPET_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let main = root.join("main.js");
        let partner = root.join("partner.js");
        fs::write(&main, "left 😀 right\r\n  tail").unwrap();
        fs::write(&partner, "base").unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&main, None, w, cx));
                app.execute("test.workspaceTemplate");
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#""workspaceSnippet":true"#)));
        view.read_with(cx, |app, cx| {
            assert_eq!(app.active_path(), Some(main.as_path()));
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(doc.snippet.is_some());
            assert_eq!(
                doc.editor.read(cx).selections(),
                vec![(6..9, false), (15..18, false)]
            );
            let other = app.tabs[app.index(&partner).unwrap()].doc().unwrap();
            assert_eq!(other.text.as_str(), "done (base) partner.js");
            assert!(other.dirty() && other.snippet.is_none());
        });
        draw(cx, "workspace-snippet");
        key(cx, "x");
        key(cx, "tab");
        key(cx, "v");
        key(cx, "tab");
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.text.as_str(), "// $1\nx 😀 x v\n  tail");
            assert!(doc.dirty() && doc.snippet.is_none());
        });
        assert_eq!(fs::read_to_string(&partner).unwrap(), "base");
        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            "left 😀 right\r\n  tail"
        );
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command", "id":"test.insertTemplate",
                "args":[" ${1:${TM_FILENAME_BASE/(.+)/${1:/capitalize}/}} = $1;$0",[[2,6]]]
            }));
        });
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.snippet.is_some() && doc.text.ends_with("tail Main = Main;")));
        draw(cx, "snippet-transform");
        key(cx, "q");
        key(cx, "tab");
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(doc.text.ends_with("tail q = q;") && doc.snippet.is_none());
        });
        println!(
            "Verified multi-file snippets, transformed variables, linked edits, Tab and unsaved buffers."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_BRACKETS_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| a.bracket_pairs.contains_key("gpui-comments"));
        let editor = view.update(cx, |a, cx| {
            let editor = a.tabs[a.active].doc().unwrap().editor.clone();
            editor.update(cx, |s, cx| {
                s.set_selections(vec![(9..9, false), (1..1, false)], cx)
            });
            editor
        });
        key(cx, "cmd-shift-\\");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selections()
            == vec![(12..12, false), (6..6, false)]);
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                a.command(&Cmd("editor.action.selectToBracket"), w, cx)
            })
            .unwrap();
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selections()
            == vec![(9..13, true), (1..7, true)]);
        draw(cx, "editor-brackets");
        key(cx, "cmd-alt-backspace");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "a😀\nbcd");
        view.read_with(cx, |_, cx| {
            assert_eq!(
                editor.read(cx).selections(),
                vec![(7..9, true), (1..5, true)]
            )
        });
        key(cx, "cmd-z");
        wait_for!(
            |a: &Workbench, cx: &App| editor.read(cx).value().as_str() == "a(😀)\nb[cd]"
                && !a.tabs[a.active].dirty()
        );
        key(cx, "cmd-shift-z");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "a😀\nbcd");
        assert_eq!(fs::read_to_string(&file).unwrap(), "a(😀)\r\nb[cd]");
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                assert!(a.open_file(&root.join("sample.demo-comments"), None, w, cx));
            })
            .unwrap();
        wait_for!(
            |a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().language() == "gpui-comments"
        );
        view.read_with(cx, |a, _| {
            a.send(json!({"type":"command","id":"test.comments","args":[
                "editor.action.selectToBracket", {"selectBrackets":false}
            ]}))
        });
        wait_for!(|a: &Workbench, _: &App| a
            .output
            .iter()
            .any(|s| s.contains(r#""selected":["β😀"]"#)));
        view.read_with(cx, |a, _| {
            let doc = a.tabs[a.active].doc().unwrap();
            assert_eq!(doc.selection.0.character, 2);
            assert_eq!(doc.selection.1.character, 5);
            assert!(!doc.dirty());
        });
        println!(
            "Verified bracket jumps, reversed multi-cursor selections, undo, redo and extension-defined UTF-16 selections."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_COMMENTS_PROBE").is_some() {
        let syntax = |app: &Workbench| {
            app.comment_syntax
                .get("gpui-comments")
                .and_then(|s| s.line.clone())
        };
        wait_for!(|app: &Workbench, _: &App| syntax(app).as_deref() == Some("!!"));
        let editor = view.update(cx, |app, cx| {
            app.set_mode(app.active, "rust".into(), true, cx);
            let editor = app.tabs[app.active].doc().unwrap().editor.clone();
            editor.update(cx, |s, cx| {
                s.set_selections(vec![(8..10, true), (3..7, false)], cx)
            });
            editor
        });
        key(cx, "cmd-/");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "// ab 😀\n// cd");
        assert_eq!(
            view.read_with(cx, |_, cx| editor.read(cx).selections()),
            vec![(14..16, true), (6..10, false)]
        );
        key(cx, "cmd-k");
        key(cx, "cmd-c");
        wait_for!(
            |_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "// // ab 😀\n// // cd"
        );
        key(cx, "cmd-k");
        key(cx, "cmd-u");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "// ab 😀\n// cd");
        key(cx, "cmd-/");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "ab 😀\ncd");
        key(
            cx,
            if cfg!(target_os = "linux") {
                "ctrl-shift-a"
            } else {
                "alt-shift-a"
            },
        );
        wait_for!(
            |_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "ab /* 😀 */\n/* cd */"
        );
        draw(cx, "editor-comments");
        key(cx, "cmd-z");
        wait_for!(
            |app: &Workbench, cx: &App| editor.read(cx).value().as_str() == "ab 😀\ncd"
                && !app.tabs[app.active].dirty()
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "ab 😀\r\ncd");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&root.join("sample.demo-comments"), None, w, cx));
            })
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().unwrap().language()
                == "gpui-comments"
        );
        let text_is =
            |app: &Workbench, text: &str| app.tabs[app.active].doc().unwrap().text.as_ref() == text;
        let ask = |cx: &mut gpui::AsyncApp, args: Value| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":"test.comments","args":args}))
            });
        };
        ask(cx, json!(["editor.action.commentLine"]));
        wait_for!(|app: &Workbench, _: &App| text_is(app, "!!     hello")
            && app
                .output
                .iter()
                .any(|s| s.contains(r#""text":"!!     hello""#)));
        key(cx, "cmd-/");
        wait_for!(|app: &Workbench, _: &App| text_is(app, "    hello"));
        ask(cx, json!(["register", {"lineComment":"#"}]));
        wait_for!(|app: &Workbench, _: &App| syntax(app).as_deref() == Some("#"));
        key(cx, "cmd-/");
        wait_for!(|app: &Workbench, _: &App| text_is(app, "    # hello"));
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| text_is(app, "    hello"));
        ask(cx, json!(["dispose", 0]));
        wait_for!(|app: &Workbench, _: &App| syntax(app).as_deref() == Some("!!"));
        view.update(cx, |app, _| {
            app.settings.workspace =
                json!({"[gpui-comments]":{"editor.comments.insertSpace":false}});
        });
        key(cx, "cmd-/");
        wait_for!(|app: &Workbench, _: &App| text_is(app, "!!    hello"));
        println!(
            "Verified comment shortcuts, chords, multiple selections, undo and extension comment syntax registration and disposal."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LINE_COMMANDS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("test.selectCursors"));
        let editor = view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().editor.clone()
        });
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selections().len() == 3);
        view.read_with(cx, |app,_| app.send(json!({
            "type":"command","id":"test.inspectCursors","args":["editor.action.transformToUppercase"]
        })));
        wait_for!(
            |app: &Workbench, cx: &App| editor.read(cx).value().as_str() == "RED 😀\nRED"
                && app
                    .output
                    .iter()
                    .any(|s| s.contains(r#""selected":["RED","RED","😀"]"#))
        );
        assert_eq!(
            view.read_with(cx, |_, cx| editor.read(cx).selections()),
            vec![(9..12, true), (0..3, false), (4..8, true)]
        );
        draw(cx, "line-commands");
        key(cx, "cmd-z");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red 😀\nred");
        view.update(cx, |app, cx| {
            app.set_selection(app.active, Pos::default(), Pos::default(), cx)
        });
        key(cx, "alt-down");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red\nred 😀");
        key(cx, "cmd-enter");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red\nred 😀\n");
        key(cx, "cmd-z");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red\nred 😀");
        key(cx, "cmd-z");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red 😀\nred");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("editor.action.joinLines"), w, cx)
            })
            .unwrap();
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red 😀 red");
        assert_eq!(fs::read_to_string(&file).unwrap(), "red 😀\nred");
        println!(
            "Verified extension-driven Unicode case changes, cursor direction, line movement, insertion, joining and atomic undo."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_MULTI_CURSOR_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("test.selectCursors"));
        let editor = view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().editor.clone()
        });
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selections().len() == 3);
        assert_eq!(
            view.read_with(cx, |_, cx| editor.read(cx).selections()),
            vec![(9..12, true), (0..3, false), (4..8, true)]
        );
        view.read_with(cx, |app, cx| {
            assert!(
                app.palette_entries(cx)
                    .any(|(item, _)| item.id == "test.inspectCursors")
            );
            app.execute("test.inspectCursors");
        });
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#""cursors":[[1,3,1,0],[0,0,0,3],[0,6,0,4]]"#)));
        draw(cx, "multi-cursor");
        key(cx, "x");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "x x\nx");
        key(cx, "cmd-z");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "red 😀\nred");
        view.read_with(cx, |app, _| app.execute("removeSecondaryCursors"));
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selections().len() == 1);
        view.read_with(cx, |app, cx| {
            assert!(
                !app.palette_entries(cx)
                    .any(|(item, _)| item.id == "test.inspectCursors")
            );
        });
        view.update(cx, |app, cx| {
            app.set_selection(app.active, Pos::default(), Pos::default(), cx)
        });
        key(cx, "cmd-d");
        key(cx, "cmd-d");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selections().len() == 2);
        key(cx, "y");
        wait_for!(|_: &Workbench, cx: &App| editor.read(cx).value().as_str() == "y 😀\ny");
        assert_eq!(fs::read_to_string(&file).unwrap(), "red 😀\nred");
        println!(
            "Verified multi-cursor selection direction, UTF-16 events, menu contexts, typing, undo, extension commands and Add Next Occurrence."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RECENT_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        key(cx, "cmd-w");
        wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());
        draw(cx, "recent-welcome");
        key(cx, "ctrl-r");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Recent))
                && app
                    .choices
                    .first()
                    .is_some_and(|item| item.title == "notes.txt")
        );
        draw(cx, "recent-files");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&file));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let cargo = root.join("Cargo.toml");
                assert!(app.preview_file(&cargo, None, w, cx));
                app.choose_recent(w, cx);
                assert!(matches!(app.picker, Some(Picker::Recent)));
                let entries = &cx.global::<recent::List>().0;
                assert!(!entries.contains(&recent::Entry::File(cargo.clone())));
                assert!(entries.contains(&recent::Entry::project(&app.workspace.project).unwrap()));
                app.dismiss(w, cx);
                app.command(&Cmd("group.keep"), w, cx);
                assert_eq!(cx.global::<recent::List>().0[0], recent::Entry::File(cargo));
                app.settings.workspace["workbench.editor.enablePreview"] = json!(false);
                let main = root.join("src/main.rs");
                assert!(app.preview_file(&main, None, w, cx));
                assert_eq!(cx.global::<recent::List>().0[0], recent::Entry::File(main));
                app.choose_recent(w, cx);
                assert!(!app.choices.is_empty());
                // Simulate a second window clearing the shared list.
                cx.set_global(recent::List::default());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.choices.is_empty());
        println!(
            "Verified Open Recent, welcome links, project and file entries, and preview exclusion."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_REOPEN_PROBE").is_some() {
        let sample = root.join("closed.txt");
        fs::write(&sample, "a😀bc\n").unwrap();
        let anchor = Pos {
            line: 0,
            character: 4,
        };
        let caret = Pos {
            line: 0,
            character: 1,
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&sample, Some(caret), w, cx));
                app.command(&Cmd("workbench.action.moveEditorToBelowGroup"), w, cx);
                app.command(&Cmd("group.pin"), w, cx);
                app.set_mode(app.active, "rust".into(), true, cx);
                app.set_selection(app.active, anchor, caret, cx);
            })
            .unwrap();
        draw(cx, "");
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().unwrap().selection
                == (anchor, caret)
        );
        // The shortcut leaves a pinned editor open.
        key(cx, "cmd-w");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.index(&sample).unwrap();
                app.close_editors(closing::PINNED, Some(ix), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.groups.len() == 1 && app.index(&sample).is_none());
        fs::write(&sample, "a😀bc\nnew contents").unwrap();
        key(cx, "cmd-shift-t");
        wait_for!(
            |app: &Workbench, _: &App| app.active_path() == Some(sample.as_path())
                && app.tabs[app.active].doc().unwrap().selection == (anchor, caret)
        );
        view.read_with(cx, |app, _| {
            assert_eq!(app.groups.len(), 2);
            assert!(app.groups.layout.root().0 && app.groups.is_pinned(app.active));
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.mode.as_deref(), Some("rust"));
            assert_eq!(doc.text.as_ref(), "a😀bc\nnew contents");
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let first = root.join("Cargo.toml");
                let second = root.join("src/main.rs");
                assert!(app.open_file(&first, Some(Pos::default()), w, cx));
                assert!(app.open_file(&second, Some(Pos::default()), w, cx));
                app.command(&Cmd("group.closeSaved"), w, cx);
                assert!(app.index(&first).is_none() && app.index(&second).is_none());
                app.command(&Cmd("reopenClosed"), w, cx);
                let group = app.groups.indices(1);
                assert_eq!(
                    group,
                    [
                        app.index(&sample).unwrap(),
                        app.index(&first).unwrap(),
                        app.index(&second).unwrap()
                    ]
                );
                app.close(app.index(&first).unwrap(), w, cx);
                app.close(app.index(&second).unwrap(), w, cx);
                assert!(app.open_file(&second, Some(Pos::default()), w, cx));
                app.command(&Cmd("reopenClosed"), w, cx);
                assert_eq!(app.active_path(), Some(first.as_path()));
            })
            .unwrap();
        draw(cx, "reopen-editor");
        eprintln!(
            "Verified Reopen Closed Editor, pinned groups, UTF-16 selections, batches and already-open guards."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CREATE_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("test.createNotebook"));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if book.path.is_none() && book.dirty
                && book.untitled_uri.as_deref() == Some("untitled:Untitled-1.gpnb?gpui.text-notebook"))
        );
        draw(cx, "notebook-untitled");
        let save = |cx: &mut gpui::AsyncApp, path| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.saves.destinations.push_back(path);
                    app.command(&Cmd("save"), w, cx);
                })
                .unwrap();
        };
        save(cx, None);
        wait_for!(|app: &Workbench, _: &App| app.saves.destinations.is_empty());
        view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
        let path = root.join("populated.gpnb");
        save(cx, Some(path.clone()));
        wait_for!(
            |app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active)
                && !app.tabs[app.active].dirty()
        );
        let data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(data["cells"][0]["text"], "hello");
        assert_eq!(data["metadata"]["label"], "notebook metadata");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("newNotebook"), w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if book.path.is_none() && !book.dirty && book.cell_handle(0).is_none())
        );
        let empty = root.join("empty.gpnb");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("addCode"), w, cx);
                assert!(app.tabs[app.active].dirty());
                app.saves.destinations.push_back(Some(empty.clone()));
                app.prompt_notebook_as(app.active, true, w, cx);
            })
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active)
                && app.notebook_index(&empty).is_none()
                && empty.exists()
        );
        println!(
            "Verified untitled notebook creation, cancellation, Save As and close after save."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_KERNEL_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("kernel.gpnb");
        fs::write(
            &path,
            br#"{"cells":[{"language":"plaintext","text":"Run me"}]}"#,
        )
        .unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if book.kernel.detecting)
        );
        draw(cx, "notebook-discovery");
        view.read_with(cx, |app, _| app.execute("test.discoveryDone"));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if !book.kernel.detecting)
        );
        let command = |cx: &mut gpui::AsyncApp, command| {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.command(&Cmd(command), w, cx))
                .unwrap();
        };
        command(cx, "runCell");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if book.kernel.started && book.kernel.interruptible
            && book.kernel.label.as_deref() == Some("Whole Notebook"))
        );
        draw(cx, "notebook-execution");
        command(cx, "notebook.interruptExecution");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if !book.kernel.busy && book.kernel.variables)
        );
        command(cx, "notebook.openVariablesView");
        wait_for!(|app: &Workbench, _: &App| matches!(&app.picker,
            Some(Picker::Extension{items:Some(items), ..}) if items.iter().any(|r| r.label == "rows")));
        draw(cx, "notebook-variables");
        key(cx, "escape");
        command(cx, "notebook.selectKernel");
        wait_for!(|app: &Workbench, _: &App| matches!(&app.picker,
            Some(Picker::Extension{items:Some(items), ..}) if items.iter().any(|r| r.label == "Choose remote 0")));
        draw(cx, "notebook-kernels");
        key(cx, "escape");
        println!(
            "Verified controller discovery, notebook execution, interrupt, source and variable pickers."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_STATUS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("status.gpnb");
        let cells = (0..30)
            .map(|i| {
                json!({
                    "language":if i==0 {"markdown"} else {"plaintext"}, "text":format!("Cell {i}")
                })
            })
            .collect::<Vec<_>>();
        fs::write(&path, json!({"cells":cells}).to_string()).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
        draw(cx, "");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Notebook(book))
                if book.has_status(0) && book.has_status(1))
        );
        draw(cx, "notebook-cell-status");
        let [left, right] = view.read_with(cx, |app, _| {
            let Tab::Notebook(book) = &app.tabs[app.active] else {
                unreachable!()
            };
            assert!(!book.has_status(29));
            book.status_points(1).unwrap()
        });
        assert!(left.x < right.x);
        click(cx, left.x.into(), left.y.into());
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["inspect",1,true]"#)));
        click(cx, right.x.into(), right.y.into());
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["opaque",true,1,0]"#)));
        view.read_with(cx, |app, _| app.execute("cellStatus.dispose"));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Notebook(book))
                if !book.has_status(0) && !book.has_status(1))
        );
        println!(
            "Verified visible notebook cell status items, both alignments, original cells, opaque commands and disposal."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_CELLS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("cells.gpnb");
        fs::write(&path, br#"{"cells":[{"language":"markdown","text":"Heading"},{"language":"plaintext","text":"hello"}]}"#).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Notebook(book))
                if app.notebook_cell_buttons(&book.id, 760.).row(1, 1).len() == 1)
        );
        view.read_with(cx, |app, _| {
            let Tab::Notebook(book) = &app.tabs[app.active] else {
                unreachable!()
            };
            let buttons = app.notebook_cell_buttons(&book.id, 760.);
            for (i, label) in ["Inspect Markdown", "Inspect Code"].into_iter().enumerate() {
                let row = buttons.row(i, i as u64);
                assert_eq!(row[0].label, label);
                assert!(row[0].art.is_some());
                assert!(buttons.has_more(i, i as u64));
            }
            let narrow = app.notebook_cell_buttons(&book.id, 395.);
            assert!(narrow.row(1, 1).is_empty() && narrow.has_more(1, 1));
        });
        // The menu has what the button has no room for, and the right click
        // has everything.
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let menu = |width| app.cell_items(1, width, w, cx).unwrap().titles();
                let (all, wide, narrow) = (menu(None), menu(Some(760.)), menu(Some(395.)));
                let has = |menu: &[String], title: &str| menu.iter().any(|entry| entry == title);
                assert!(
                    has(&all, "Inspect Code") && !has(&wide, "Inspect Code"),
                    "{wide:?}"
                );
                assert!(has(&narrow, "Inspect Code"), "{narrow:?}");
                assert!(
                    has(&all, "Split Cell") && !has(&wide, "Split Cell"),
                    "{wide:?}"
                );
                assert!(has(&wide, "Delete Cell"), "{wide:?}");
            })
            .unwrap();
        // The buttons of a cell show up under the mouse, if the user wants that.
        view.update(cx, |app, cx| {
            let key = "notebook.cellToolbarVisibility";
            app.write_preference(false, key, json!("hover"), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        let hover = |cx: &mut gpui::AsyncApp, x, y| {
            let event = gpui::MouseMoveEvent {
                position: gpui::point(px(x), px(y)),
                ..Default::default()
            };
            handle
                .update(cx, |_, w, cx| {
                    w.dispatch_event(gpui::PlatformInput::MouseMove(event), cx);
                })
                .unwrap();
            draw(cx, "");
        };
        // Both headers place Inspect immediately before More and Delete.
        // Invoke the second cell without moving the first cell's selection.
        let row = |cx: &mut gpui::AsyncApp, index| {
            view.read_with(cx, |app, _| {
                let Tab::Notebook(book) = &app.tabs[app.active] else {
                    unreachable!()
                };
                f32::from(book.place_of(index).unwrap().top()) + 15.
            })
        };
        let y = row(cx, 1);
        hover(cx, 1065., y);
        draw(cx, "notebook-cell-actions");
        click(cx, 1065., y);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["code",1,"hello",true,0]"#)));
        let y = row(cx, 0);
        hover(cx, 1065., y);
        click(cx, 1065., y);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["markup",0,"Heading",true,0]"#)));
        println!(
            "Verified notebook cell commands, original NotebookCell identity, focus preservation and overflow."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_TOOLBAR_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("toolbar.gpnb");
        fs::write(&path, br#"{"cells":[{"language":"markdown","text":"Heading"},{"language":"plaintext","text":"hello"}]}"#).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Notebook(book))
            if app.notebook_buttons(&book.id,760.).1.len() == 1)
        );
        let id = view.read_with(cx, |app, _| {
            let Tab::Notebook(book) = &app.tabs[app.active] else {
                unreachable!()
            };
            let (buttons, status) = app.notebook_buttons(&book.id, 760.);
            assert_eq!(buttons.len(), 2);
            assert!(!buttons[0].enabled);
            assert_eq!(buttons[1].label, "Inspect");
            assert!(app.has_more_tools(&book.id, 760.));
            assert_eq!(status[0].label, "Controller");
            assert!(app.notebook_buttons(&book.id, 0.).0.is_empty());
            book.id.clone()
        });
        draw(cx, "notebook-toolbar");
        // The status group is anchored to the trailing edge of the editor,
        // below the breadcrumbs.
        click(cx, 1156., 110.);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["status","notebookToolbar",true,true,0]"#)));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.select_cell_header(1, false, false, w, cx)
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .notebook_buttons(&id, 760.)
            .0
            .first()
            .is_some_and(|b| b.enabled));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let (buttons, _) = app.notebook_buttons(&id, 760.);
                app.run_notebook_toolbar(&buttons[0].action, w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#"["cell","notebookToolbar",true,true,1]"#)));
        println!(
            "Verified notebook toolbar status clicks, overflow, active cell enablement and command context."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_SELECTIONS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("multi.gpnb");
        let cells = ["heading","one","two","three","four"].into_iter().enumerate()
            .map(|(index,text)| json!({"text":text,"language":if index == 0 {"markdown"} else {"plaintext"}})).collect::<Vec<_>>();
        fs::write(&path, json!({"cells":cells}).to_string()).unwrap();
        let inspect = |cx: &mut gpui::AsyncApp, args: Value| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":"test.notebookSelections","args":args}))
            })
        };
        inspect(cx, json!(["show", [[3, 5], [0, 2]]]));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if book.selection.ranges == [3..5,0..2])
        );
        let header = |cx: &mut gpui::AsyncApp, handle, shift, toggle| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.select_cell_header(handle, shift, toggle, w, cx)
                })
                .unwrap();
        };
        header(cx, 1, false, false);
        header(cx, 3, true, false);
        header(cx, 2, false, true);
        header(cx, 0, false, true);
        inspect(cx, json!(["read"]));
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(r#""tag":"read","ranges":[[0,2],[3,4]]"#)));
        draw(cx, "notebook-selections");
        key(cx, "ctrl-enter");
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Notebook(book)) if book.has_output("ONE") && book.has_output("THREE"))
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("deleteCell"), w, cx);
                app.command(&Cmd("save"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
        let data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(data["cells"].as_array().unwrap().len(), 2);
        assert_eq!(data["cells"][0]["text"], "two");
        assert_eq!(data["cells"][1]["text"], "four");
        assert_eq!(data["cells"][0]["outputs"], json!([]));
        assert_eq!(data["cells"][1]["outputs"], json!([]));
        println!(
            "Verified notebook selection ranges, native header gestures, batch execution, deletion and save."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_COLUMNS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let first = root.join("a.gpnb");
        let second = root.join("b.gpnb");
        let contents=br#"{"cells":[{"language":"plaintext","text":"one"},{"language":"plaintext","text":"two"}]}"#;
        fs::write(&first, contents).unwrap();
        fs::write(&second, contents).unwrap();
        let run = |cx: &mut gpui::AsyncApp, args: Value| {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":"test.notebookColumns","args":args}))
            })
        };
        let seen =
            |app: &Workbench, expected: &str| app.output.iter().any(|line| line.contains(expected));
        run(cx, json!(["read", "a.gpnb"]));
        wait_for!(
            |app: &Workbench, _: &App| seen(app, r#""tag":"read","column":0"#)
                && app.tabs.len() == 1
        );
        run(cx, json!(["first", "a.gpnb", 3, true, 1]));
        wait_for!(|app: &Workbench, _: &App| seen(
            app,
            r#""tag":"first","column":3,"selected":1,"active":0,"visible":[3],"group":1"#
        ) && app.groups.selected(2)
            == app.notebook_index(&first)
            && app.active_path() == Some(&file));
        run(cx, json!(["second", "b.gpnb", -2, false]));
        wait_for!(|app: &Workbench, _: &App| seen(
            app,
            r#""tag":"second","column":2,"selected":0,"active":2,"visible":[2,3],"group":2"#
        ) && app.notebook_index(&second) == Some(app.active));
        draw(cx, "notebook-columns");
        // The chosen cell of a group that shows this notebook.
        let chosen = |app: &Workbench, group: usize| {
            let book = app.tabs[app.groups.selected(group)?].book()?;
            (book.path.as_ref() == Some(&first)).then_some(book.selection.focus)
        };
        run(cx, json!(["again", "a.gpnb", 4, true, 1]));
        wait_for!(|app: &Workbench, _: &App| seen(
            app,
            r#""tag":"again","column":4,"selected":1,"active":2,"visible":[2,3,4],"group":2"#
        ) && app.tabs.len() == 4
            && [chosen(app, 2), chosen(app, 3)] == [Some(1), Some(1)]);
        key(cx, "cmd-1");
        wait_for!(|app: &Workbench, _: &App| app.groups.focused() == 0);
        run(cx, json!(["select", "a.gpnb"]));
        wait_for!(|app: &Workbench, _: &App| seen(
            app,
            r#""tag":"select","column":4,"selected":0,"active":0,"visible":[2,3,4],"group":1"#
        ) && [chosen(app, 2), chosen(app, 3)]
            == [Some(1), Some(0)]);
        key(cx, "cmd-2");
        wait_for!(|app: &Workbench, _: &App| app.notebook_index(&second) == Some(app.active));
        key(cx, "cmd-w");
        wait_for!(|app: &Workbench, _: &App| app.groups.len() == 3
            && app.notebook_index(&second).is_none());
        run(cx, json!(["after", "a.gpnb"]));
        wait_for!(
            |app: &Workbench, _: &App| seen(app, r#""tag":"after","column":3"#)
                && [chosen(app, 1), chosen(app, 2)] == [Some(1), Some(0)]
        );
        assert_eq!(fs::read(&first).unwrap(), contents);
        println!(
            "Verified notebook model-only loading, explicit and Beside placement, simultaneous visibility, selection, focus and column changes after close."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_EDITS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("notebook-edit.gpnb");
        let original = r#"{"metadata":{"old":true},"cells":[{"language":"plaintext","text":"one"},{"language":"plaintext","text":"two"},{"language":"plaintext","text":"three"}]}"#;
        fs::write(&path, original).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
        view.read_with(cx, |app, _| app.execute("test.notebookEdits"));
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty()
            && app
                .output
                .iter()
                .any(|line| line.contains(r#""applied":true"#)));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        draw(cx, "notebook-edits");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("addCode"), w, cx);
                app.command(&Cmd("save"), w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["metadata"], json!({"title":"replacement"}));
        assert_eq!(saved["cells"].as_array().unwrap().len(), 4);
        assert_eq!(saved["cells"][0]["text"], "new heading");
        assert_eq!(saved["cells"][2]["outputs"][0][0]["base64"], "AP8=");
        assert_eq!(saved["cells"][3]["metadata"], json!({"marker":true}));
        println!(
            "Verified notebook WorkspaceEdit, subsequent local insertion, metadata and binary outputs."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_NOTEBOOK_AS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let path = root.join("source.gpnb");
        let target = root.join("copy.gpnb");
        let original = r#"{"cells":[{"language":"plaintext","text":"hello"}]}"#;
        fs::write(&path, original).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
        let slot = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("addCode"), w, cx);
                assert!(app.tabs[app.active].dirty());
                assert!(app.save(app.active, Some(file.clone()), w, cx).is_err());
                app.save(app.active, Some(target.clone()), w, cx).unwrap();
                app.active
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.notebook_index(&target) == Some(slot));
        view.downgrade().update_in(cx, |app,w,cx| {
            assert_eq!(app.active,slot);
            assert!(app.notebook_index(&path).is_none());
            assert!(matches!(&app.tabs[slot],Tab::Notebook(book) if !book.dirty && book.selection.focus == 1));
            app.command(&Cmd("addMarkdown"),w,cx);
            app.command(&Cmd("save"),w,cx);
        }).unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.tabs[slot].dirty());
        let copy: Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
        assert_eq!(copy["cells"].as_array().unwrap().len(), 3);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        println!(
            "Verified notebook Save As, selected cell, destination collision guard and subsequent Save."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_RENDERER_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        exercise_renderer(handle, &view, &root, cx).await;
        println!(
            "Verified notebook renderer inheritance and messaging through output replacement."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TREE_SELECTION_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("multi.list.focus"));
        wait_for!(|app: &Workbench, _: &App| app.on_screen("multi.list")
            && app.trees[0].0.rows.len() == 4);
        let toggle = gpui::Modifiers {
            platform: cfg!(target_os = "macos"),
            control: !cfg!(target_os = "macos"),
            ..Default::default()
        };
        let range = gpui::Modifiers {
            shift: true,
            ..Default::default()
        };
        let [first, third, fourth] = [0., 2., 3.].map(|row: f32| tree_row(cx, "multi.list", row));
        click(cx, 108., first);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 1);
        modified_click(cx, 108., third, 1, toggle);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 2);
        modified_click(cx, 108., fourth, 1, range);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 3);
        draw(cx, "tree-selection");
        let target = view.read_with(cx, |app, _| {
            let tree = &app.trees[0].0;
            assert!(!tree.selection.contains(&tree.rows[1].handle));
            let target = menus::TreeTarget::new(tree, Some(2));
            assert!(!app.tree_menu(&target).is_empty());
            target
        });
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_action(
                    Box::new(menus::TreeCommand {
                        target,
                        id: "multi.inspect".into(),
                    }),
                    cx,
                );
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["inspect","C","ACD","ACD",3,1]"#)));
        modified_click(cx, 108., first, 1, toggle);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 2);
        println!("Verified tree toggle and range selection, change events and command arguments.");
        return;
    }
    if std::env::var_os("CODE_GPUI_TREE_MENUS_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.read_with(cx, |app, _| app.execute("tools.list.focus"));
        wait_for!(|app: &Workbench, _: &App| app.on_screen("tools.list")
            && app.trees[0].0.rows.len() == 3);
        draw(cx, "");
        let (title, item) = view.read_with(cx, |app, _| {
            let tree = &app.trees[0].0;
            let title = menus::TreeTarget::new(tree, None);
            let item = menus::TreeTarget::new(tree, Some(1));
            assert!(!app.tree_menu(&title).is_empty());
            assert!(!app.tree_menu(&item).is_empty());
            assert_eq!(tree.actions[1].primary.len(), 2);
            assert_eq!(tree.actions[1].context[1].children.len(), 1);
            (title, item)
        });
        // Select the first row, click its last inline icon and invoke a
        // nested context action on another row without changing focus.
        let first = tree_row(cx, "tools.list", 0.);
        click(cx, 108., first);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 1);
        draw(cx, "tree-actions");
        click(cx, 282., first);
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|s| s.contains(r#"["run","Build",true,0,"Build"]"#)));
        for (target, id, expected) in [
            (
                item.clone(),
                "tools.inspect",
                r#"["inspect","Check",true,0,"Build"]"#,
            ),
            (
                title,
                "tools.focused",
                r#"["focused","Build",true,0,"Build"]"#,
            ),
        ] {
            handle
                .update(cx, |_, w, cx| {
                    w.dispatch_action(
                        Box::new(menus::TreeCommand {
                            target,
                            id: id.into(),
                        }),
                        cx,
                    )
                })
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| app.output.iter().any(|s| s.contains(expected)));
        }
        view.read_with(cx, |app, _| app.execute("tools.lock"));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.trees[0].0.actions[1].primary.as_slice(), [action] if action.enabled == 0)
        );
        view.read_with(cx, |app, _| app.execute("tools.replace"));
        wait_for!(|app: &Workbench, _: &App| app.tree_menu(&item).is_empty());
        println!(
            "Verified tree inline clicks, native menus, original provider identity, live conditions and stale menu rejection."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TREE_DRAG_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        view.update(cx, |app, _| app.execute("demo.Drag.focus"));
        // Without the files, there is room below the rows.
        view.update(cx, |app, _| app.expanded = false);
        wait_for!(
            |app: &Workbench, _: &App| app.on_screen("demo.Drag") && app.trees[0].0.rows.len() >= 2
        );
        // Real pointer input exercises both the row and the empty-space drop
        // targets.
        let [first, second, below] = [0., 1., 8.].map(|row: f32| tree_row(cx, "demo.Drag", row));
        drag(cx, 108., first, 108., second);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows[1].label == "Dropped on target");
        drag(cx, 108., first, 108., below);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows[1].label == "Dropped on root");
        // File-manager drops use another GPUI drag type. The extension
        // changes its label only after reading the transferred file bytes.
        let source = root.join("tree file.txt");
        fs::write(&source, "tree file α").unwrap();
        for (y, expected) in [(second, "File on target"), (below, "File on root")] {
            use gpui::{ExternalPaths, FileDropEvent, PlatformInput, point};
            let position = point(px(108.), px(y));
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_event(
                        PlatformInput::FileDrop(FileDropEvent::Entered {
                            position,
                            paths: ExternalPaths([source.clone()].into_iter().collect()),
                        }),
                        cx,
                    );
                })
                .unwrap();
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_event(
                        PlatformInput::FileDrop(FileDropEvent::Pending { position }),
                        cx,
                    );
                    w.dispatch_event(
                        PlatformInput::FileDrop(FileDropEvent::Submit { position }),
                        cx,
                    );
                })
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows[1].label == expected);
        }
        click(cx, 108., first);
        wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows[0].label == "Opened once");
        println!(
            "Verified tree row and root drops for provider items and OS files, plus click commands."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_IDENTITY_PROBE").is_some() {
        const COMPARE: &str = "workbench.action.compareEditSessionIdentities";
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_entries(cx)
            .any(|(cmd, _)| cmd.id == COMPARE));
        view.read_with(cx, |app, _| app.execute(COMPARE));
        let folders = |app: &Workbench| {
            matches!(app.picker, Some(Picker::Extension { .. }))
                && app.choices.len() == 2
                && app.choices[0].title == "API"
                && app.choices[1].title == "Web"
        };
        wait_for!(|app: &Workbench, _: &App| folders(app));
        key(cx, "enter");
        wait_for!(|app: &Workbench, cx: &App| modal::compared(cx) && folders(app));
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("The edit session identities partially match.")));
        view.read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert!(!app.output.iter().any(|line| line.contains("private-id-")));
        });
        println!(
            "Verified approved two-folder edit session comparison without exposing private identities."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_PROFILE_PROBE").is_some() {
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.profiles"));
        let type_keys = |cx: &mut gpui::AsyncApp, keys: &[&'static str]| {
            for ch in keys {
                key(cx, ch);
            }
        };
        let word = ["s", "h", "o", "r", "t", "c", "u", "t"];
        key(cx, "cmd-shift-p");
        type_keys(cx, &["e", "x", "p", "o", "r", "t", "p", "r", "e", "f"]);
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1
            && app.choices[0].title == "Profiles: Export Single Preferences...");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2
            && app.choices[1].title == "Test Profiles");
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .choices
            .iter()
            .any(|c| c.title == "test.profiles / count"));
        view.read_with(cx, |app, _| {
            let offered: Vec<_> = app
                .choices
                .iter()
                .filter(|c| c.title.starts_with("test.profiles / "))
                .map(|c| c.title.as_str())
                .collect();
            assert_eq!(offered, ["test.profiles / theme", "test.profiles / count"]);
        });
        type_keys(cx, &["c", "o", "u", "n", "t"]);
        // An installed extension has these letters too.
        wait_for!(|app: &Workbench, _: &App| app.choices.len() < 3
            && (app.choices.first()).is_some_and(|c| c.title == "test.profiles / count"));
        key(cx, "space");
        type_keys(cx, &["backspace"; 5]);
        type_keys(cx, &word);
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1
            && app.choices[0].title == "Shortcut ctrl+k ctrl+g");
        view.read_with(cx, |app, _| {
            assert!(app.picker.as_ref().is_some_and(|picker| {
                picker.prompt().ends_with("export. 1 shortcut is left out.")
            }));
        });
        key(cx, "space");
        draw(cx, "profile-shortcuts");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Profile exported. ID exported")));
        key(cx, "cmd-shift-p");
        type_keys(cx, &["i", "m", "p", "o", "r", "t", "p", "r", "e", "f"]);
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1
            && app.choices[0].title == "Profiles: Import Single Preferences...");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2
            && app.choices[1].title == "Test Profiles");
        key(cx, "down");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .picker
            .as_ref()
            .is_some_and(|picker| picker.prompt().starts_with("Profile ID or URI")));
        type_keys(cx, &word);
        type_keys(cx, &["s", "enter"]);
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1
            && app.choices[0].title == "Shortcut ctrl+k ctrl+g");
        view.read_with(cx, |app, _| {
            assert!(app.choices[0].detail.contains("Overlaps"));
        });
        key(cx, "space");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Profile preferences imported.")));
        let saved =
            fs::read_to_string(settings::profile().unwrap().join("keybindings.json")).unwrap();
        assert!(saved.contains("// Kept through an import") && saved.contains("demo.send"));
        assert_eq!(saved.matches("ctrl+k ctrl+g").count(), 2);
        // The imported rule takes effect without a restart and wins the overlap.
        let (wrap, side) = view.read_with(cx, |app, _| (app.active_wraps(), app.sidebar_visible));
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_shortcut("wrap", "alt-z", cx)
            .contains(' '));
        type_keys(cx, &["ctrl-k", "ctrl-g"]);
        view.read_with(cx, |app, cx| {
            assert!(app.picker.is_none());
            assert_ne!(app.active_wraps(), wrap);
            assert_eq!(app.sidebar_visible, side);
            modal::verify_profile(cx);
        });
        println!(
            "Verified profile preference and shortcut export, provider import with an overlap review, and immediate dispatch."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_LIVE_ROOTS_PROBE").is_some() {
        let events = |app: &Workbench| {
            app.channels
                .items
                .values()
                .find(|c| c.label == "Live Roots")
                .map(|c| {
                    c.text()
                        .lines()
                        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
        let (sender, editor, config) = view.read_with(cx, |app, _| {
            app.execute("fixture.roots.setup");
            (
                app.host.as_ref().unwrap().sender.clone(),
                app.tabs[0].doc().unwrap().editor.clone(),
                app.workspace.project.file.clone().unwrap(),
            )
        });
        wait_for!(|app: &Workbench, _: &App| !events(app).is_empty());
        let initial = fs::read(&config).unwrap();
        // A message belongs to a repository, whatever happens to the folders.
        source_control::Repository::init_fixture(&root);
        view.update(cx, |app, cx| app.look_again(cx));
        wait_for!(|app: &Workbench, _: &App| app.repositories.shown_root() == Some(&*root));
        handle
            .update(cx, |_, w, cx| w.focus(&editor.focus_handle(cx), cx))
            .unwrap();
        key(cx, "x");
        wait_for!(|app: &Workbench, _: &App| app.tabs[0].dirty());
        let draft = view.read_with(cx, |a, _| a.tabs[0].doc().unwrap().text.clone());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.git_commit
                    .input
                    .update(cx, |input, cx| input.set_value("First draft", w, cx));
                app.folder_changes.decisions.push_back(false);
                app.execute("fixture.roots.add");
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.folder_changes.decisions.is_empty());
        assert_eq!(fs::read(&config).unwrap(), initial);
        view.update(cx, |app, _| {
            assert_eq!(events(app).len(), 1);
            app.folder_changes.decisions.push_back(true);
            app.execute("fixture.roots.add");
        });
        let extra = root.join("extra");
        wait_for!(|app: &Workbench, _: &App| events(app).len() == 2);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert_eq!(events(app)[1]["added"], json!([extra]));
                assert_eq!(
                    app.settings
                        .tab_size(Some(&extra.join("child.txt")), "plaintext")
                        .tab_size,
                    7
                );
                assert_eq!(app.workspace.project.folders[1].name, "Extra");
                app.folder_changes.decisions.push_back(true);
                app.move_folder(&extra, true, w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| events(app).len() == 3);
        view.update(cx, |app, cx| {
            assert_eq!(app.workspace.root, extra);
            assert_eq!(app.git_root(), root);
            assert_eq!(
                app.git_commit.input.read(cx).value().as_ref(),
                "First draft"
            );
            assert_eq!(events(app)[2]["folders"][0]["name"], "Extra");
            assert_eq!(events(app)[2]["added"], json!([]));
            assert_eq!(events(app)[2]["removed"], json!([]));
            app.folder_changes.decisions.push_back(true);
            app.execute("fixture.roots.remove");
        });
        wait_for!(|app: &Workbench, _: &App| events(app).len() == 4);
        view.update(cx, |app, cx| {
            assert_eq!(events(app)[3]["removed"], json!([root]));
            assert!(app.require_trust(cx));
            assert!(app.host.as_ref().unwrap().sender.same_channel(&sender));
            let doc = app.tabs[0].doc().unwrap();
            assert_eq!(doc.editor, editor);
            assert!(doc.dirty());
            assert_eq!(doc.text, draft);
            // The open file still needs it.
            assert_eq!(app.git_root(), root);
            let message = app.git_commit.input.read(cx).value();
            assert_eq!(message.as_ref(), "First draft");
            assert_eq!(
                workspace::Project::open(vec![config.clone()]).unwrap(),
                app.workspace.project
            );
            assert!(
                fs::read_to_string(&config)
                    .unwrap()
                    .contains("// preserved")
            );
            assert_eq!(app.folder_changes.revision, 3);
        });
        draw(cx, "live-roots");
        println!(
            "Verified live folder approval, rejection, add, move, removal, workspace persistence, dirty editor and Git draft identity."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_ROOTS_PROBE").is_some() {
        wait_for!(|a: &Workbench, _: &App| !a.extensions.is_empty());
        view.read_with(cx, |app, _| {
            assert!(app.trust.trusted);
            assert_eq!(
                app.settings
                    .tab_size(app.active_path(), "plaintext")
                    .tab_size,
                7
            );
            assert_eq!(app.settings.tab_size(Some(&file), "plaintext").tab_size, 3);
            assert_eq!(
                app.workspace.project.relative(app.active_path().unwrap()),
                Path::new("Web/notes.txt")
            );
            assert_eq!(
                app.workspace.rows().iter().filter(|e| e.depth == 0).count(),
                2
            );
        });
        draw(cx, "multi-root");
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.quick-input-test"));
        view.read_with(cx, |app, _| app.execute("quick.testFolder"));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. }))
                && app.choices.len() == 2
                && app.choices[0].title == "API"
                && app.choices[1].title == "Web"
        );
        draw(cx, "workspace-folder-picker");
        key(cx, "w");
        wait_for!(|app: &Workbench, _: &App| app.selected == 0
            && app.choices.first().is_some_and(|row| row.title == "Web"));
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none()
            && app
                .output
                .iter()
                .any(|line| line.contains(r#""name":"Web","index":1,"same":true"#)));
        println!(
            "Verified extension workspace folder selection with original named root identity."
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("terminalNew"), w, cx);
                assert!(matches!(
                    app.picker,
                    Some(Picker::TerminalFolder(terminals::Destination::Panel(None)))
                ));
                assert_eq!(app.choices[0].index, 1);
                app.dismiss(w, cx);
            })
            .unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("workbench.action.moveEditorToBelowGroup"), w, cx)
            })
            .unwrap();
        draw(cx, "stacked");
        drag(cx, 600., 386., 600., 316.);
        wait_for!(|a: &Workbench, _: &App| (a.groups.layout.root().1 - 0.4).abs() < 0.01);
        click(cx, 500., 112.);
        wait_for!(|a: &Workbench, _: &App| a.groups.layout.root().0 && a.groups.focused() == 0);
        click(cx, 500., 510.);
        wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 1);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("group.toggleLayout"), w, cx)
            })
            .unwrap();
        view.read_with(cx, |app, _| {
            assert!(app.groups.split() && !app.groups.layout.root().0 && app.active == 1)
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.new_file(w, cx);
                app.command(&Cmd("workbench.action.moveEditorToBelowGroup"), w, cx);
                assert_eq!(app.groups.len(), 3);
                assert_eq!(app.groups.focused(), 2);
            })
            .unwrap();
        draw(cx, "nested-groups");
        drag(cx, 875., 386., 875., 316.);
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.groups.layout,groups::Layout::Split{children,..} if (children[1].root().1-0.4).abs()<0.01)
        );
        key(cx, "cmd-1");
        wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 0);
        key(cx, "cmd-2");
        wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 1);
        key(cx, "cmd-3");
        wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 2);
        key(cx, "cmd-w");
        wait_for!(|a: &Workbench, _: &App| a.groups.len() == 2 && a.active == 1);
        drag(cx, 700., 52., 314., 52.);
        wait_for!(|app: &Workbench, _: &App| app.groups.indices(0) == [1, 0]);
        drag(cx, 315., 52., 665., 52.);
        wait_for!(|app: &Workbench, _: &App| app.groups.indices(0) == [0, 1] && app.active == 1);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("group.pin"), w, cx);
                assert_eq!(app.groups.indices(0), [1, 0]);
                app.new_file(w, cx);
                let draft = app.tabs[app.active].doc().unwrap().editor.clone();
                draft.update(cx, |s, cx| s.replace_all("keep me", w, cx));
                app.changed(app.active, w, cx);
                app.command(&Cmd("group.closeSaved"), w, cx);
                assert_eq!(app.tabs.len(), 2);
                assert!(app.groups.is_pinned(0));
                assert!(app.tabs[app.active].dirty());
            })
            .unwrap();
        draw(cx, "pinned-tabs");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let id = app.tabs[0].tab_id();
                app.tab_action(&tabs::TabAction::Pin(id, false), w, cx);
                assert!(!app.groups.is_pinned(0));
                assert_eq!(app.active, 1);
            })
            .unwrap();
        eprintln!(
            "Verified multi-root layout, nested dividers, tab drag, pins and closing saved editors."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_HTML_EMBEDDED_PROBE").is_some() {
        let path = root.join("embedded.html");
        let style = "<style>.card { colr: #ff6633; display: gri; }</style>";
        let script = "<script>const api = { enabled: true }; api.ena; const broken = ;</script>";
        let source = format!("{style}\n{script}");
        fs::write(&path, &source).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.host.is_none());
                let caret = Pos {
                    line: 0,
                    character: style.find("gri;").unwrap() + 3,
                };
                assert!(app.open_file(&path, Some(caret), w, cx));
                assert!(app.host.is_some());
            })
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| ["css", "javascript"].iter().enumerate().all(
                |(line, language)| app.problems.iter().any(|problem| problem.path == path
                    && problem.line == line
                    && problem.source.as_deref() == Some(*language))
            )
        );
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"grid"));
        draw(cx, "html-style-value");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.contains("display: grid;")));
        view.downgrade()
            .update_in(cx, |app, _, cx| {
                let caret = Pos {
                    line: 1,
                    character: script.find("ena;").unwrap() + 3,
                };
                app.set_selection(app.active, caret, caret, cx);
            })
            .unwrap();
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"enabled"));
        draw(cx, "html-script-member");
        key(cx, "enter");
        let expected = source.replace("gri;", "grid;").replace("ena;", "enabled;");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == expected));
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        eprintln!(
            "Verified HTML diagnostics and independent CSS and JavaScript completions in one unsaved buffer."
        );
        return;
    }

    if std::env::var_os("CODE_GPUI_MARKDOWN_PREVIEW_PROBE").is_some() {
        markdown_preview_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }

    if std::env::var_os("CODE_GPUI_MARKDOWN_EDITING_PROBE").is_some() {
        markdown_editing_probe::exercise(&view, cx, &root, draw, key).await;
        return;
    }

    if std::env::var_os("CODE_GPUI_MARKDOWN_PROBE").is_some() {
        let path = root.join("guide.md");
        let source = "# Introduction\n\n## Setup Guide\n\n[See](#set)";
        fs::write(&path, source).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.host.is_none());
                assert!(app.open_file(
                    &path,
                    Some(Pos {
                        line: 4,
                        character: 10
                    }),
                    w,
                    cx
                ));
                assert!(app.host.is_some());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Extension host started")));
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"#setup-guide"));
        draw(cx, "markdown-completion");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|d| d.text.ends_with("[See](#setup-guide)") && d.dirty()));
        key(cx, "cmd-shift-o");
        wait_for!(|app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::DocumentSymbols { .. })
        ) && app.choices.len() == 2);
        draw(cx, "markdown-outline");
        key(cx, "down");
        key(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().is_some_and(|d| d
                .selection
                .0
                .line
                == 2
                && d.selection.1.line == 2)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        println!(
            "Verified Markdown activation, heading completion and outline navigation in an unsaved document."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_EMMET_PROBE").is_some() {
        let path = root.join("links.html");
        let source = "a.cta\n\nul>li.item$*2";
        fs::write(&path, source).unwrap();
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                assert!(a.host.is_none());
                assert!(a.open_file(
                    &path,
                    Some(Pos {
                        line: 0,
                        character: 5
                    }),
                    w,
                    cx
                ));
            })
            .unwrap();
        wait_for!(|a: &Workbench, cx: &App| a
            .palette_entries(cx)
            .any(|(c, _)| c.id == "editor.emmet.action.expandAbbreviation"));
        view.read_with(cx, |a, _| a.execute("workbench.action.showEmmetCommands"));
        wait_for!(
            |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Commands))
                && a.choices
                    .iter()
                    .any(|c| c.title == "Emmet: Expand Abbreviation")
                && a.choices
                    .iter()
                    .any(|c| c.title.contains("Wrap with Abbreviation"))
        );
        // The palette knows the keys once it is open.
        wait_for!(|a: &Workbench, cx: &App| a
            .palette_entries(cx)
            .any(|(c, key)| c.id == "editor.emmet.action.expandAbbreviation" && key.is_some()));
        draw(cx, "emmet-commands");
        key(cx, "escape");
        key(cx, "tab");
        wait_for!(
            |a: &Workbench, cx: &App| a.tabs[a.active].doc().is_some_and(|d| d
                .text
                .starts_with("<a href=\"\" class=\"cta\"></a>")
                && d.snippet.is_some()
                && d.current_selection(cx).1.character == 9)
        );
        key(cx, "tab");
        wait_for!(|a: &Workbench, cx: &App| a.tabs[a.active]
            .doc()
            .is_some_and(|d| d.snippet.is_none() && d.current_selection(cx).1.character == 23));
        key(cx, "down");
        key(cx, "tab");
        wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
            .doc()
            .is_some_and(|d| d.text.contains("\n  \n")));
        key(cx, "cmd-z");
        wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
            .doc()
            .is_some_and(|d| d.text.contains("\n\nul>")));
        key(cx, "down");
        key(cx, if cfg!(windows) { "end" } else { "cmd-right" });
        key(cx, "ctrl-space");
        wait_for!(|a: &Workbench, _: &App| suggested(a).first() == Some(&"ul>li.item$*2"));
        draw(cx, "emmet-completion");
        key(cx, "enter");
        wait_for!(
            |a: &Workbench, _: &App| a.tabs[a.active].doc().is_some_and(|d| d.snippet.is_some()
                && d.text.contains("<li class=\"item1\"></li>")
                && d.text.contains("<li class=\"item2\"></li>"))
        );
        draw(cx, "emmet-expanded");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        println!(
            "Verified Emmet command filtering, opt-in Tab expansion, snippet navigation, indent fallback, undo and nested HTML suggestions."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_HTML_PROBE").is_some() {
        let path = root.join("page.html");
        let source = "<arti";
        fs::write(&path, source).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.host.is_none());
                let caret = Pos {
                    line: 0,
                    character: source.len(),
                };
                assert!(app.open_file(&path, Some(caret), w, cx));
                assert!(app.host.is_some());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Extension host started")));
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"article"));
        draw(cx, "html-completion");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "<article"));
        key(cx, ">");
        wait_for!(|app: &Workbench, cx: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "<article></article>"
                && doc.current_selection(cx).1.character == 9));
        key(cx, "left");
        key(cx, "left");
        wait_for!(
            |app: &Workbench, _: &App| app.tabs[app.active].doc().is_some_and(|doc| doc
                .selection
                .1
                .character
                == 7)
        );
        view.read_with(cx, |app, _| app.execute("editor.action.linkedEditing"));
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| app.linked_names(&doc.editor).len() == 2));
        draw(cx, "html-linked-tags");
        for _ in 0..6 {
            key(cx, "backspace");
        }
        for letter in ["delete", "m", "a", "i", "n"] {
            key(cx, letter);
        }
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text == "<main></main>"));
        key(cx, "cmd-shift-o");
        wait_for!(|app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::DocumentSymbols { .. })
        ) && app
            .choices
            .iter()
            .any(|row| row.title == "main"));
        draw(cx, "html-symbols");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        eprintln!(
            "Verified automatic HTML activation, completion, tag closing, linked editing and symbols."
        );
        return;
    }

    if std::env::var_os("CODE_GPUI_CSS_PROBE").is_some() {
        let path = root.join("style.scss");
        let source = "$tone: #ff6633;\n.card { color: $tone; display: gri; }";
        fs::write(&path, source).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.host.is_none());
                let caret = Pos {
                    line: 1,
                    character: ".card { color: $tone; display: gri".len(),
                };
                assert!(app.open_file(&path, Some(caret), w, cx));
                assert!(app.host.is_some());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Extension host started")));
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"grid"));
        draw(cx, "scss-completion");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.contains("display: grid;")));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("format"), w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.contains("\n    display: grid;")));
        key(cx, "cmd-shift-o");
        wait_for!(|app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::DocumentSymbols { .. })
        ) && app
            .choices
            .iter()
            .any(|row| row.title == "$tone")
            && app.choices.iter().any(|row| row.title == ".card"));
        draw(cx, "scss-symbols");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        eprintln!(
            "Verified automatic SCSS activation, local color and rule symbols, value completion and formatting."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_JSON_PROBE").is_some() {
        let path = root.join("config.json");
        let source = r#"{"$schema":"./local.json", "en"}"#;
        fs::write(&path, source).unwrap();
        fs::write(root.join("local.json"),
            r#"{"type":"object","properties":{"enabled":{"type":"boolean","default":true,"description":"Run locally"}}}"#).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.host.is_none());
                assert!(app.open_file(
                    &path,
                    Some(Pos {
                        line: 0,
                        character: source.len() - 2
                    }),
                    w,
                    cx
                ));
                assert!(app.host.is_some());
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Extension host started")));
        key(cx, "ctrl-space");
        wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"enabled"));
        draw(cx, "json-completion");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.contains(r#""enabled": true"#)));
        key(cx, "escape");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("format"), w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.contains("\n    \"enabled\": true")));
        key(cx, "cmd-shift-o");
        wait_for!(|app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::DocumentSymbols { .. })
        ) && app
            .choices
            .iter()
            .any(|row| row.title == "enabled"));
        draw(cx, "json-symbols");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        eprintln!(
            "Verified bundled JSON schema completion, formatting and symbol navigation without installed extensions."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_TYPESCRIPT_PROBE").is_some() {
        let path = root.join("example.ts");
        let source = "const api = { enabled: true }; api.";
        fs::write(&path, source).unwrap();
        view.downgrade()
            .update_in(cx, |a, window, cx| {
                assert!(a.host.is_none());
                a.open_file(
                    &path,
                    Some(Pos {
                        line: 0,
                        character: source.len() as _,
                    }),
                    window,
                    cx,
                );
                assert!(a.host.is_some());
            })
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| a
            .output
            .iter()
            .any(|line| line.contains("Extension host started")));
        key(cx, "ctrl-space");
        wait_for!(|a: &Workbench, _: &App| suggested(a).contains(&"enabled"));
        draw(cx, "typescript");
        key(cx, "enter");
        wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
            .doc()
            .unwrap()
            .text
            .ends_with("api.enabled"));
        eprintln!(
            "Verified automatic TypeScript activation and native completion with no installed extensions."
        );
        let module = root.join("math.ts");
        let dest = root.join("numbers.ts");
        let importer = root.join("app.ts");
        let before = "import { two } from './math';\nconsole.log(two);";
        fs::write(&module, "export const two = 2;").unwrap();
        fs::write(&importer, before).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&importer, None, w, cx));
                app.edit_entry(module.clone(), false, true, w, cx);
            })
            .unwrap();
        cx.update(|cx| answers::expect(cx, "Update imports for 'numbers.ts'?", "Yes"));
        for ch in ["n", "u", "m", "b", "e", "r", "s", "enter"] {
            key(cx, ch);
        }
        let after = before.replace("./math", "./numbers");
        wait_for!(|app: &Workbench, _: &App| dest.is_file()
            && app
                .index(&importer)
                .and_then(|i| app.tabs[i].doc())
                .is_some_and(|doc| doc.dirty() && doc.text.as_str() == after));
        assert!(cx.update(|cx| answers::done(cx)));
        assert!(!module.exists());
        assert_eq!(fs::read_to_string(&importer).unwrap(), before);
        draw(cx, "typescript-move");
        println!("Verified reviewed import updates in an unsaved editor after Explorer rename.");
        return;
    }
    wait_for!(|a: &Workbench, _: &App| a.installed.len() == 1
        && a.extensions
            .iter()
            .any(|ext| ext.id == "code-gpui.workbench-extension"));
    if std::env::var_os("CODE_GPUI_SPLIT_PROBE").is_some() {
        view.read_with(cx, |a, _| a.execute("test.panelBeside"));
        wait_for!(|a: &Workbench, _: &App| a.groups.split() && a.active == 0);
        for fraction in [0.5_f32, 0.375] {
            let (width, height) = handle
                .update(cx, |_, w, cx| {
                    view.update(cx, |app, cx| {
                        app.groups.layout.resize(1, fraction);
                        cx.notify();
                        let size = w.viewport_size();
                        let width =
                            (f32::from(size.width) - 48. - app.sidebar_width) * (1. - fraction);
                        (width as i32, f32::from(size.height) as i32 - 92)
                    })
                })
                .unwrap();
            wait_for!(|a: &Workbench, _: &App| a
                .output
                .iter()
                .filter_map(|line| line.strip_prefix("Beside viewport "))
                .any(|size| size.split_once('x').is_some_and(|(x, y)| x
                    .parse::<i32>()
                    .is_ok_and(|w| w.abs_diff(width) <= 3)
                    && y.parse::<i32>().is_ok_and(|h| h.abs_diff(height) <= 3))));
            println!("Verified native split webview at {width} × {height} (±3 px).");
        }
        #[cfg(windows)]
        {
            key(cx, "ctrl-2");
            wait_for!(|a: &Workbench, _: &App| a.active == 1
                && a.output
                    .iter()
                    .any(|s| s.contains("Beside panel [2,true,true]")));
            key(cx, "ctrl-shift-p");
            wait_for!(|a: &Workbench, _: &App| a.picker.is_some());
            key(cx, "escape");
            key(cx, "ctrl-w");
            wait_for!(|a: &Workbench, _: &App| !a.groups.split() && a.tabs.len() == 1);
            view.read_with(cx, |a, _| a.execute("test.openSidebar"));
            wait_for!(|a: &Workbench, _: &App| a
                .secondary_pane()
                .is_some_and(|p| p.panel.visible())
                && a.output
                    .iter()
                    .any(|s| s.contains("Secondary view connected")));
            let id = view.read_with(cx, |a, _| a.secondary_pane().unwrap().id.clone());
            key(cx, "ctrl-alt-b");
            wait_for!(|a: &Workbench, _: &App| !a.secondary.visible
                && a.secondary_pane().is_some_and(|p| !p.panel.visible()));
            key(cx, "ctrl-alt-b");
            wait_for!(|a: &Workbench, _: &App| a
                .secondary_pane()
                .is_some_and(|p| p.id == id && p.panel.visible()));
            println!("Verified WebView2 panel activation, close and retained sidebar visibility.");
            key(cx, "ctrl-alt-b");
            key(cx, "ctrl-alt-i");
            wait_for!(|a: &Workbench, _: &App| a
                .status
                .iter()
                .any(|item| item.entry.text == "Document Inspector updated")
                && a.tabs
                    .get(a.active)
                    .and_then(Tab::pane)
                    .is_some_and(|p| p.panel.visible()));
            println!("Verified the installed Document Inspector and its message round trip.");
            key(cx, "ctrl-w");
            key(cx, "ctrl-w");
            wait_for!(|a: &Workbench, _: &App| a.tabs.is_empty());
            exercise_custom_editors(handle, &view, &root, cx).await;
        }
        println!("Verified split webview dimensions at two editor group sizes.");
        return;
    }
    if std::env::var_os("CODE_GPUI_SCM_HISTORY_PROBE").is_some() {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("scm"), w, cx))
            .unwrap();
        wait_for!(
            |app: &Workbench, _: &App| app.scm.entries.values().any(|e| e
                .model
                .has_history_provider
                && e.model.has_artifact_provider
                && !e.model.input.visible)
        );
        let id = view.update(cx, |app, cx| {
            let id = *app.scm.entries.keys().next().unwrap();
            app.select_provider(Some(id), cx);
            id
        });
        draw(cx, "scm-provider-history");
        view.update(cx, |app, cx| app.browse_scm_provider(id, "history", cx));
        for label in ["main", "Improve notes", "notes.txt"] {
            wait_for!(|app: &Workbench, _: &App| matches!(&app.picker,
                Some(Picker::Extension { items: Some(items), .. })
                    if items.first().is_some_and(|item| item.label == label)));
            key(cx, "enter");
        }
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(d, _))
            if d.original == "history-test:/notes.txt?old" && d.modified == "history-test:/notes.txt?new")
        );
        draw(cx, "scm-history-diff");
        view.update(cx, |app, cx| app.browse_scm_provider(id, "artifacts", cx));
        for label in ["Builds", "Build 42"] {
            wait_for!(|app: &Workbench, _: &App| matches!(&app.picker,
                Some(Picker::Extension { items: Some(items), .. })
                    if items.first().is_some_and(|item| item.label == label)));
            key(cx, "enter");
        }
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Opened Build 42")));
        view.read_with(cx, |app, _| app.execute("history.disable"));
        wait_for!(|app: &Workbench, _: &App| app
            .scm
            .entries
            .get(&id)
            .is_some_and(|e| !e.model.has_history_provider && !e.model.has_artifact_provider));
        println!("Verified SCM history, a virtual diff, artifact commands and provider removal.");
        return;
    }
    if std::env::var_os("CODE_GPUI_SCM_DIFF_PROBE").is_some() {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("scm"), w, cx))
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| a.scm.entries.values().any(|e| !e
            .model
            .groups
            .is_empty()
            && e.model.status.len() == 1));
        let target = view.update(cx, |app, cx| {
            let id = *app.scm.entries.keys().next().unwrap();
            app.select_provider(Some(id), cx);
            let model = &app.scm.entries[&id].model;
            assert_eq!(model.status[0].text, "main");
            assert!(model.status[0].icon.is_some());
            let group = &model.groups[0];
            let item = &group.resources[0];
            let target = menus::ScmTarget {
                handle: id,
                group: Some(group.handle),
                resource: Some(item.handle),
                menu: item.menu,
            };
            assert!(!app.scm_menu(target).is_empty());
            assert_eq!(app.scm_comparisons(target).count(), 2);
            app.scm_status_command(id, 0, model.status_version, cx);
            target
        });
        wait_for!(|a: &Workbench, _: &App| a
            .output
            .iter()
            .any(|s| s.contains("Branch for Fixture SCM")));
        for (i, name) in ["Working Tree", "Staged"].iter().enumerate() {
            let action = view.read_with(cx, |a, _| a.scm_comparisons(target).nth(i).unwrap().1);
            handle
                .update(cx, |_, w, cx| w.dispatch_action(Box::new(action), cx))
                .unwrap();
            wait_for!(
                |a: &Workbench, _: &App| matches!(a.front_tab(), Some(Tab::Diff(d, _))
                if d.title == format!("notes.txt ({name})") && d.original.starts_with("fixture-base:")
                    && d.modified.ends_with("/notes.txt"))
            );
        }
        draw(cx, "scm-quick-diff");
        view.read_with(cx, |a, _| a.execute("compare.dispose"));
        wait_for!(|a: &Workbench, _: &App| a.scm.active.is_none() && a.scm.entries.is_empty());
        println!(
            "Verified SCM status commands, primary and secondary comparisons and provider disposal."
        );
        return;
    }
    if std::env::var_os("CODE_GPUI_SCM_PROBE").is_some() {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("scm"), w, cx))
            .unwrap();
        wait_for!(|a: &Workbench, _: &App| a
            .scm
            .entries
            .values()
            .any(|e| !e.model.groups.is_empty()));
        let id = view.update(cx, |app, cx| {
            let id = *app.scm.entries.keys().next().unwrap();
            app.select_provider(Some(id), cx);
            let group = &app.scm.entries[&id].model.groups[0];
            assert_eq!(group.resources.len(), 4);
            app.scm_resource(id, group.handle, group.resources[1].handle, false, cx);
            id
        });
        wait_for!(|app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains("Inspected d false")));
        draw(cx, "scm-provider");
        let (provider, group, item) = view.read_with(cx, |app, _| {
            let g = &app.scm.entries[&id].model.groups[0];
            let resource = &g.resources[1];
            let provider = menus::ScmTarget {
                handle: id,
                group: None,
                resource: None,
                menu: 0,
            };
            let group = menus::ScmTarget {
                group: Some(g.handle),
                menu: g.menu,
                ..provider
            };
            let item = menus::ScmTarget {
                resource: Some(resource.handle),
                menu: resource.menu,
                ..group
            };
            for target in [provider, group, item] {
                assert!(!app.scm_menu(target).is_empty());
            }
            assert_eq!(app.scm_actions(item)[1].children.len(), 1);
            (provider, group, item)
        });
        for (target, command, expected) in [
            (provider, "fixture.repoAction", "SCM provider fixture"),
            (group, "fixture.groupAction", "SCM group changes"),
            (item, "fixture.nestedAction", "SCM resource d"),
        ] {
            handle
                .update(cx, |_, w, cx| {
                    w.dispatch_action(
                        Box::new(menus::ScmCommand {
                            folder: None,
                            target,
                            id: command.into(),
                        }),
                        cx,
                    )
                })
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| app
                .output
                .iter()
                .any(|line| line.contains(expected)));
        }
        view.read_with(cx, |app, _| app.execute("fixture.lock"));
        wait_for!(
            |app: &Workbench, _: &App| matches!(app.scm_actions(item), [action] if action.enabled == 0)
        );
        println!("Verified native SCM menus, original source control objects and live enablement.");
        handle
            .update(cx, |_, w, cx| {
                w.focus(&view.read(cx).scm.entries[&id].input.focus_handle(cx), cx);
            })
            .unwrap();
        view.read_with(cx, |app, _| app.execute("fixture.validate"));
        key(cx, "cmd-a");
        key(cx, "x");
        wait_for!(|app: &Workbench, _: &App| app.scm.entries[&id]
            .model
            .input
            .validation
            .as_ref()
            .is_some_and(|v| v.severity == 2 && v.message == "x at 1"));
        draw(cx, "scm-validation");
        key(cx, "left");
        wait_for!(|app: &Workbench, _: &App| app.scm.entries[&id]
            .model
            .input
            .validation
            .as_ref()
            .is_some_and(|v| v.message == "x at 0"));
        key(cx, "cmd-enter");
        wait_for!(
            |app: &Workbench, cx: &App| app.output.iter().any(|s| s.contains("Submitted x"))
                && app.scm.entries[&id].input.read(cx).value().is_empty()
        );
        view.read_with(cx, |app, _| app.execute("fixture.dispose"));
        wait_for!(|app: &Workbench, _: &App| app.scm.active.is_none() && app.scm.entries.is_empty());
        draw(cx, "");
        println!(
            "Verified native SCM resource actions, input changes, keyboard submission and disposal."
        );
        return;
    }
    let bindings = std::env::var_os("CODE_GPUI_BINDINGS_PROBE").is_some();
    if bindings || std::env::var_os("CODE_GPUI_SAVE_PROBE").is_some() {
        exercise_saving(handle, view, root, cx).await;
        if !bindings {
            println!("Verified native save participants, formatting and delayed Auto Save.");
        }
        return;
    }
    key(cx, "cmd-shift-p");
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Commands)));
    draw(cx, "palette");
    key(cx, "escape");
    view.update(cx, |app, _| app.execute("gpui.documents.focus"));
    wait_for!(|a: &Workbench, _: &App| a.on_screen("gpui.documents")
        && a.trees[0].0.rows.iter().any(|row| row.label == "notes.txt"));
    draw(cx, "tree");
    key(cx, "cmd-shift-e");
    key(cx, "cmd-1");
    wait_for!(|a: &Workbench, cx: &App| a
        .palette_entries(cx)
        .any(|(cmd, _)| cmd.id == "menus.enable"));
    key(cx, "cmd-alt-e");
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s.contains("menus enabled")));
    view.update(cx, |app, cx| {
        assert!(
            !app.palette_entries(cx)
                .any(|(cmd, _)| cmd.id == "menus.action")
        );
        app.set_selection(
            0,
            Pos::default(),
            Pos {
                line: 0,
                character: 3,
            },
            cx,
        );
    });
    key(cx, "cmd-k");
    key(cx, "cmd-7");
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s.contains(r#"["chord","abc"]"#)));
    key(cx, "cmd-shift-p");
    // A whole id finds its command, and the start of one does not.
    for ch in ["m", "e", "n", "u", "s", ".", "a", "c", "t", "i", "o"] {
        key(cx, ch);
    }
    let shows = |a: &Workbench| {
        a.choices
            .iter()
            .any(|item| item.title == "Selection Action")
    };
    view.read_with(cx, |a, _| assert!(!shows(a)));
    key(cx, "n");
    // Commands with similar names may follow it.
    wait_for!(|a: &Workbench, _: &App| a
        .choices
        .first()
        .is_some_and(|item| item.title == "Selection Action"));
    draw(cx, "extension-commands");
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s.contains(r#"["palette","abc"]"#)));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(!app.text_items(w, cx).is_empty());
            assert!(!app.title_items(0., 0, w, cx).is_empty());
        })
        .unwrap();
    draw(cx, "");
    handle
        .update(cx, |_, window, cx| {
            window.dispatch_action(
                Box::new(menus::MenuCommand {
                    id: "menus.inspect".into(),
                    menu_uri: None,
                    explorer: false,
                    resource: Some(file.clone()),
                }),
                cx,
            );
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s.contains("notes.txt")));
    handle
        .update(cx, |_, window, cx| {
            window.dispatch_action(
                Box::new(menus::MenuCommand {
                    id: "menus.inspect".into(),
                    menu_uri: None,
                    explorer: true,
                    resource: Some(root.join("Cargo.toml")),
                }),
                cx,
            );
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s.contains("Cargo.toml")));
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(file.as_path()))
    });
    view.read_with(cx, |app, _| app.execute("menus.clear"));
    wait_for!(|a: &Workbench, cx: &App| !a
        .palette_entries(cx)
        .any(|(cmd, _)| cmd.id == "menus.action"));
    println!(
        "Verified setContext, extension chords, Command Palette visibility and native menu actions."
    );
    key(cx, "alt-shift-f");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text.as_ref() == "abc 😀\n");
    view.update(cx, |app, cx| {
        app.set_selection(
            0,
            Pos::default(),
            Pos {
                line: 0,
                character: 3,
            },
            cx,
        );
    });
    key(cx, "cmd-shift-p");
    // Distinguish the extension from the native Transform to Uppercase.
    for ch in ["u", "p", "p", "e", "r", "c", "a", "s", "e", "s", "e", "l"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| a
        .choices
        .first()
        .is_some_and(|item| item.title == "GPUI: Uppercase Selection"));
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text.as_ref() == "ABC 😀\n");
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text.as_ref() == "abc 😀\n");
    key(cx, "cmd-shift-z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text.as_ref() == "ABC 😀\n");
    key(cx, "cmd-s");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "ABC 😀\n");
    view.update(cx, |app, cx| {
        app.set_selection(
            0,
            Pos {
                line: 1,
                character: 0,
            },
            Pos {
                line: 1,
                character: 0,
            },
            cx,
        )
    });
    key(cx, "ctrl-space");
    wait_for!(|a: &Workbench, _: &App| {
        let menu = a.completion.menu();
        menu.is_some_and(|menu| menu.selected.is_some())
    });
    key(cx, "down");
    view.read_with(cx, |a, _| {
        assert_eq!(a.completion.menu().unwrap().selected, Some(1))
    });
    // The first row is the next one after the last, and the other way round.
    key(cx, "up");
    key(cx, "up");
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text.ends_with("TODO: "));
    view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":"test.liveTabs","args":["closeActive"]}))
    });
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|line| line == "Tab closed false"));
    view.read_with(cx, |a, _| assert!(a.tabs[0].dirty()));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("compareSaved"), w, cx))
        .unwrap();
    wait_for!(
        |a: &Workbench, _: &App| matches!(a.front_tab(), Some(Tab::Diff(editor,_)) if editor.original.starts_with("code-gpui-saved:"))
    );
    draw(cx, "compare-saved");
    key(cx, "alt-f5");
    key(cx, "alt-shift-f5");
    key(cx, "cmd-w");
    wait_for!(
        |a: &Workbench, cx: &App| a.active_path() == Some(file.as_path())
            && a.tabs[0].dirty()
            && a.palette_entries(cx)
                .any(|(command, _)| command.id == "gpui.inspectDocument")
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "ABC 😀\n");
    println!(
        "Verified Compare Active File with Saved preserves unsaved work and the file on disk."
    );
    key(cx, "cmd-alt-i");
    wait_for!(|a: &Workbench, _: &App| matches!(a.tabs.last(), Some(Tab::Web(_))));
    draw(cx, "");
    wait_for!(|a: &Workbench, _: &App| a
        .status
        .iter()
        .any(|item| item.entry.text == "Document Inspector updated"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.close(1, w, cx);
            app.open_file(&root.join("src/main.rs"), None, w, cx);
        })
        .unwrap();
    draw(cx, "");
    cx.background_executor()
        .timer(Duration::from_millis(350))
        .await;
    draw(cx, "editor");
    view.read_with(cx, |a, _| a.execute("test.watchExplorer"));
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s == "Explorer ready"));
    // Select the workspace root and exercise both Explorer title buttons.
    click(cx, 110., 82.);
    click(cx, 110., 82.);
    click(cx, 204., 52.);
    wait_for!(|a: &Workbench, _: &App| a
        .explorer
        .edit
        .as_ref()
        .is_some_and(|e| e.folder && !e.rename));
    for ch in ["d", "r", "a", "f", "t", "enter"] {
        key(cx, ch)
    }
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s == "Explorer create draft"));
    click(cx, 179., 52.);
    wait_for!(|a: &Workbench, _: &App| a
        .explorer
        .edit
        .as_ref()
        .is_some_and(|e| !e.folder && !e.rename));
    for ch in ["p", "l", "a", "n"] {
        key(cx, ch)
    }
    draw(cx, "explorer-create");
    key(cx, "enter");
    wait_for!(
        |a: &Workbench, _: &App| a.active_path() == Some(root.join("draft/plan").as_path())
            && a.output.iter().any(|s| s == "Explorer create plan")
    );
    key(cx, "z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[2].dirty());
    let action = |cx: &mut gpui::AsyncApp, action: menus::ExplorerAction| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(action), cx))
            .unwrap();
    };
    action(cx, menus::ExplorerAction::Rename(root.join("draft"), true));
    wait_for!(|a: &Workbench, _: &App| a.explorer.edit.as_ref().is_some_and(|e| e.rename));
    for ch in ["w", "o", "r", "k", "enter"] {
        key(cx, ch)
    }
    wait_for!(
        |a: &Workbench, _: &App| a.active_path() == Some(root.join("work/plan").as_path())
            && a.output
                .iter()
                .any(|s| s == "Explorer rename draft -> work")
    );
    key(cx, "down");
    wait_for!(
        |a: &Workbench, _: &App| a.explorer.selection.cursor.as_deref()
            == Some(root.join("work/plan").as_path())
    );
    key(cx, "f2");
    wait_for!(|a: &Workbench, _: &App| a
        .explorer
        .edit
        .as_ref()
        .is_some_and(|e| e.rename && !e.folder));
    draw(cx, "explorer-rename");
    for ch in ["b", "r", "i", "e", "f", "enter"] {
        key(cx, ch)
    }
    wait_for!(
        |a: &Workbench, _: &App| a.active_path() == Some(root.join("work/brief").as_path())
            && a.output
                .iter()
                .any(|s| s == "Explorer rename plan -> brief")
    );
    assert!(!root.join("draft").exists());
    assert_eq!(fs::read_to_string(root.join("work/brief")).unwrap(), "");
    cx.update(answers::install);
    cx.update(|cx| {
        let question = "“brief” has unsaved changes. Delete it anyway?";
        answers::expect(cx, question, "Cancel");
    });
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-backspace"
        } else {
            "delete"
        },
    );
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    cx.update(|cx| {
        let question = "Delete “work” with unsaved changes in 1 file?";
        answers::expect(cx, question, "Cancel");
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.ask_trash(root.join("work"), w, cx))
        .unwrap();
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert!(root.join("work/brief").is_file());
    cx.update(|cx| cx.reset_prompt_builder());
    key(cx, "escape");
    key(cx, "cmd-1");
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[2].dirty());
    key(cx, "cmd-shift-z");
    key(cx, "cmd-s");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    assert_eq!(fs::read_to_string(root.join("work/brief")).unwrap(), "z");
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified inline creation, file and folder rename, retained undo and edits, Trash guard and extension events."
    );

    scm_test::exercise(handle, &view, &root, cx).await;

    let js = root.join("imports.js");
    let source = "const value = ans";
    fs::write(&js, source).unwrap();
    let start = Pos {
        line: 0,
        character: 17,
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&js, Some(start), w, cx));
        })
        .unwrap();
    draw(cx, "");
    view.read_with(cx, |a, cx| {
        let doc = a.tabs[a.active].doc().unwrap();
        assert_eq!(doc.current_selection(cx), (start, start));
        assert_eq!(doc.selection, (start, start));
    });
    let suggestions = |a: &Workbench, _: &App| suggested(a).contains(&"answer");
    view.read_with(cx, |a, _| a.execute("test.triggerCompletion"));
    wait_for!(suggestions);
    key(cx, "escape");
    view.read_with(cx, |a, _| assert!(!a.tabs[a.active].dirty()));
    key(cx, "ctrl-space");
    wait_for!(suggestions);
    key(cx, "escape");
    view.update(cx, |app, cx| {
        app.set_selection(
            app.active,
            Pos {
                line: 0,
                character: 14,
            },
            start,
            cx,
        );
        app.toast = None;
    });
    key(cx, "a");
    wait_for!(suggestions);
    // Input stays in the buffer while suggestions are open.
    key(cx, "n");
    key(cx, "s");
    wait_for!(|a: &Workbench, cx: &App| suggestions(a, cx)
        && suggested(a).first() == Some(&"answer")
        && a.tabs[a.active].doc().unwrap().text.as_ref() == source
        && a.picker.is_none());
    draw(cx, "completion");
    key(cx, "tab");
    let end = Pos {
        line: 1,
        character: 22,
    };
    wait_for!(|a: &Workbench, cx: &App| {
        let doc = a.tabs[a.active].doc().unwrap();
        suggestions(a, cx)
            && a.output.iter().any(|s| s == "Completion accepted answer")
            && doc.text.as_ref() == "import { answer } from \"./answer\";\nconst value = answer()"
            && doc.current_selection(cx) == (end, end)
    });
    key(cx, "escape");
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().text.as_ref() == source);
    assert_eq!(fs::read_to_string(&js).unwrap(), source);
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified suggestion cancellation, lazy import, follow-up command, caret and atomic undo."
    );

    let member = root.join("member.js");
    let prefix = "const value = math";
    fs::write(&member, prefix).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(
                &member,
                Some(Pos {
                    line: 0,
                    character: prefix.len()
                }),
                w,
                cx
            ));
        })
        .unwrap();
    key(cx, ".");
    wait_for!(|a: &Workbench, _: &App| suggested(a).len() == 1
        && a.completion.focused().unwrap().data.detail.as_deref() == Some("Member of math"));
    draw(cx, "completion-member");
    let caret = view.read_with(cx, |app, cx| {
        let state = app.tabs[app.active].doc().unwrap().editor.read(cx);
        let geo = state.prepaint_caret_geometry().unwrap();
        let bounds = geo.cursor_bounds();
        (
            f32::from(bounds.left()) + 20.,
            f32::from(bounds.top() + geo.scroll_offset().y + geo.line_height()) + 12.,
        )
    });
    click(cx, caret.0, caret.1);
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().text.as_ref()
            == "const value = math.answer"
    );
    key(cx, "cmd-z");
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty() && a.completion.menu().is_none());
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified automatic suggestions, editor typing, Tab, dot trigger and pointer acceptance."
    );

    let snippets = root.join("snippets.js");
    fs::write(&snippets, "").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&snippets, Some(Pos::default()), w, cx));
        })
        .unwrap();
    draw(cx, "");
    let snippet_state = |cx: &gpui::AsyncApp| {
        view.read_with(cx, |a, cx| {
            let doc = a.tabs[a.active].doc().unwrap();
            (
                doc.text.to_string(),
                doc.editor.read(cx).selections(),
                doc.snippet.is_some(),
            )
        })
    };
    view.read_with(cx, |a, _| a.execute("test.insertPair"));
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().snippet.is_some());
    assert_eq!(
        snippet_state(cx),
        (
            "const key = { key: value };".to_string(),
            vec![(6..9, false), (14..17, false)],
            true
        )
    );
    draw(cx, "snippet");
    for ch in ["n", "a", "m", "e"] {
        key(cx, ch);
    }
    assert_eq!(
        snippet_state(cx),
        (
            "const name = { name: value };".to_string(),
            vec![(10..10, false), (19..19, false)],
            true
        )
    );
    key(cx, "tab");
    assert_eq!(snippet_state(cx).1, [(21..26, false)]);
    key(cx, "shift-tab");
    assert_eq!(snippet_state(cx).1, [(6..10, false), (15..19, false)]);
    key(cx, "tab");
    key(cx, "x");
    key(cx, "tab");
    assert_eq!(
        snippet_state(cx),
        (
            "const name = { name: x };".to_string(),
            vec![(25..25, false)],
            false
        )
    );
    key(cx, "cmd-a");
    for ch in ["p", "a", "i", "r"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| suggested(a).first() == Some(&"pair"));
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().snippet.is_some());
    assert_eq!(
        snippet_state(cx),
        ("pair(left, right)".to_string(), vec![(5..9, false)], true)
    );
    key(cx, "tab");
    assert_eq!(snippet_state(cx).1, [(11..16, false)]);
    key(cx, "tab");
    assert_eq!(
        snippet_state(cx),
        (
            "pair(left, right)".to_string(),
            vec![(16..16, false)],
            false
        )
    );
    key(cx, "cmd-z");
    assert_eq!(snippet_state(cx).0, "pair");
    key(cx, "cmd-a");
    view.read_with(cx, |a, _| a.execute("test.insertPair"));
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().snippet.is_some());
    key(cx, "escape");
    let (_, selections, active) = snippet_state(cx);
    assert!(!active && selections.len() == 1);

    // This extension has only a manifest and a snippet file, no entrypoint.
    key(cx, "cmd-a");
    for ch in ["l", "o", "g", "p", "a", "i", "r"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| suggested(a).first() == Some(&"logpair"));
    key(cx, "tab");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().snippet.is_some());
    let expected = (
        r#"console.log("value", value);"#.to_string(),
        vec![(13..18, false), (21..26, false)],
        true,
    );
    assert_eq!(snippet_state(cx), expected);
    key(cx, "escape");
    key(cx, "cmd-a");
    key(cx, "x");
    key(cx, "cmd-a");
    key(cx, "cmd-shift-p");
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Commands)));
    for ch in ["i", "n", "s", "e", "r", "t", "s", "n", "i", "p"] {
        key(cx, ch);
    }
    draw(cx, "snippet-command");
    // The command of a test extension comes first by name.
    wait_for!(|a: &Workbench, _: &App| a
        .choices
        .get(1)
        .is_some_and(|c| c.title == "Snippets: Insert Snippet"));
    key(cx, "down");
    key(cx, "enter");
    // The snippets of the language are in the list, too.
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Extension { .. })));
    for ch in ["l", "o", "g", "p"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| a
        .choices
        .first()
        .is_some_and(|c| c.title == "logpair" && c.detail == "Log a named value"));
    draw(cx, "snippet-picker");
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().snippet.is_some());
    assert_eq!(snippet_state(cx), expected);
    key(cx, "escape");
    println!("Verified a declarative extension through typing and the Insert Snippet picker.");

    key(cx, "cmd-a");
    view.read_with(cx, |a, _| a.execute("test.insertChoice"));
    let choices = |a: &Workbench, _: &App| {
        a.completion
            .menu()
            .is_some_and(|m| m.choice && suggested(a).len() == 3)
    };
    wait_for!(choices);
    draw(cx, "snippet-choices");
    key(cx, "down");
    key(cx, "enter");
    let green = r#"const green = "green"; // note"#;
    assert_eq!(
        snippet_state(cx),
        (green.to_string(), vec![(26..30, false)], true)
    );
    key(cx, "shift-tab");
    wait_for!(choices);
    assert_eq!(
        view.read_with(cx, |a, _| a.completion.menu().unwrap().selected),
        Some(1)
    );
    key(cx, "escape");
    assert!(snippet_state(cx).2);
    assert!(view.read_with(cx, |a, _| a.completion.menu().is_none()));
    key(cx, "ctrl-space");
    wait_for!(choices);
    draw(cx, "");
    let (x, y) = view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
        let geometry = editor.prepaint_caret_geometry().unwrap();
        let caret = geometry.cursor_bounds();
        (
            f32::from(caret.left()) + 22.,
            f32::from(caret.top() + geometry.scroll_offset().y + geometry.line_height()) + 59.,
        )
    });
    click(cx, x, y);
    assert_eq!(
        snippet_state(cx),
        (
            r#"const blue = "blue"; // note"#.to_string(),
            vec![(24..28, false)],
            true
        )
    );
    key(cx, "tab");
    assert!(!snippet_state(cx).2);
    key(cx, "cmd-z");
    assert_eq!(snippet_state(cx).0, green);
    println!(
        "Verified linked snippet choices, reverse navigation, mouse, keyboard, Escape and atomic undo."
    );
    assert_eq!(fs::read_to_string(&snippets).unwrap(), "");
    key(cx, "cmd-s");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified linked and completion snippets, Tab, Shift+Tab, explicit final caret, Escape and undo."
    );

    let help_path = root.join("signatures.js");
    fs::write(&help_path, "pair").unwrap();
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            assert!(app.open_file(
                &help_path,
                Some(Pos {
                    line: 0,
                    character: 4
                }),
                window,
                cx
            ));
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.signatures.open.contains('('));
    let has_hint = |a: &Workbench, _: &App| {
        a.signatures
            .visible
            .as_ref()
            .is_some_and(|hint| hint.help.signatures.len() == 2)
    };
    key(cx, "(");
    wait_for!(has_hint);
    draw(cx, "signature-first");
    click(cx, 479., 142.);
    assert_eq!(
        view.read_with(cx, |a, _| a.signatures.visible.as_ref().unwrap().index),
        1
    );
    key(cx, "up");
    key(cx, "down");
    assert_eq!(
        view.read_with(cx, |a, _| a.signatures.visible.as_ref().unwrap().index),
        1
    );
    key(cx, "1");
    key(cx, ",");
    wait_for!(|a: &Workbench, _: &App| a
        .signatures
        .visible
        .as_ref()
        .is_some_and(|hint| hint.index == 1 && hint.help.active_parameter == Some(1)));
    key(cx, "up");
    draw(cx, "signature-second");
    key(cx, "ctrl-space");
    wait_for!(|a: &Workbench, cx: &App| a.completion.menu().is_some() && has_hint(a, cx));
    draw(cx, "signature-suggest");
    key(cx, "escape");
    assert!(view.read_with(cx, has_hint));
    key(cx, "escape");
    assert!(!view.read_with(cx, has_hint));
    key(cx, "cmd-shift-space");
    wait_for!(has_hint);
    key(cx, "escape");
    view.read_with(cx, |a, _| a.execute("test.triggerSignature"));
    wait_for!(has_hint);
    key(cx, ")");
    wait_for!(|a: &Workbench, _: &App| a.signatures.visible.is_none());
    assert_eq!(
        view.read_with(cx, |a, _| a.tabs[a.active].doc().unwrap().text.to_string()),
        "pair(1,)"
    );
    key(cx, "cmd-s");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified signature triggers, overloads, retriggers, completion coexistence and dismissal."
    );

    let symbols = root.join("symbols.js");
    fs::write(
        &symbols,
        "class Animal {\n  /*🐈*/ speak() {}\n}\nconst answer = 42;",
    )
    .unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&symbols, Some(Pos::default()), w, cx));
        })
        .unwrap();
    let has_symbols = |a: &Workbench, _: &App| {
        matches!(a.picker, Some(Picker::DocumentSymbols { .. }))
            && a.choices.len() == 3
            && a.choices[1].title == "speak"
            && a.choices[1].detail.contains("Animal")
            && a.choices[1].glyph.is_some()
    };
    key(cx, "cmd-shift-o");
    wait_for!(has_symbols);
    draw(cx, "symbols");
    key(cx, "backspace");
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Files)));
    key(cx, "@");
    wait_for!(has_symbols);
    key(cx, "s");
    key(cx, "p");
    wait_for!(|a: &Workbench, _: &App| a.choices.len() == 1 && a.choices[0].title == "speak");
    key(cx, "enter");
    wait_for!(|a: &Workbench, cx: &App| a.picker.is_none()
        && a.tabs[a.active].doc().unwrap().current_selection(cx)
            == (
                Pos {
                    line: 1,
                    character: 9
                },
                Pos {
                    line: 1,
                    character: 14
                }
            ));
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!("Verified document symbols, Quick Open mode changes and UTF-16 name selection.");

    fs::write(&symbols, "// Symbols\nexport function greet() {}\n").unwrap();
    key(cx, "cmd-p");
    key(cx, "#");
    wait_for!(
        |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::WorkspaceSymbols { .. }))
            && a.choices.len() == 2
    );
    key(cx, "escape");
    key(cx, "cmd-t");
    for ch in ["g", "r", "t"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| a.choices.len() == 1
        && a.choices[0].title == "greet"
        && a.choices[0].detail == "demo • symbols.js");
    draw(cx, "workspace-symbols");
    key(cx, "enter");
    wait_for!(|a: &Workbench, cx: &App| a.picker.is_none()
        && a.active_path() == Some(&symbols)
        && a.tabs[a.active].doc().unwrap().current_selection(cx)
            == (
                Pos {
                    line: 1,
                    character: 16
                },
                Pos {
                    line: 1,
                    character: 21
                }
            ));
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!("Verified workspace search, fuzzy ranking and resolved navigation to a closed file.");

    let formatting = root.join("formatting.js");
    let unformatted = "let x=1; let y=2;\n";
    fs::write(&formatting, unformatted).unwrap();
    let column = |character| Pos { line: 0, character };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&formatting, Some(column(17)), w, cx));
        })
        .unwrap();
    for _ in 0..8 {
        key(cx, "shift-left");
    }
    draw(cx, "");
    view.read_with(cx, |a, cx| {
        let doc = a.tabs[a.active].doc().unwrap();
        assert_eq!(doc.current_selection(cx), (column(17), column(9)));
    });
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().selection
            == (column(17), column(9))
    );
    key(cx, "cmd-k");
    key(cx, "cmd-f");
    wait_for!(|a: &Workbench, cx: &App| {
        let doc = a.tabs[a.active].doc().unwrap();
        doc.text.as_ref() == "let x=1; let y = 2;\n"
            && doc.current_selection(cx) == (column(19), column(9))
    });
    draw(cx, "format-selection");
    assert_eq!(fs::read_to_string(&formatting).unwrap(), unformatted);
    key(cx, "cmd-z");
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().text.as_ref() == unformatted
    );
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd(formatters::DOCUMENT_WITH), w, cx)
        })
        .unwrap();
    wait_for!(
        |a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Extension { .. }))
            && a.choices.len() == 3
    );
    draw(cx, "format-picker");
    for ch in ["p", "r", "o", "v"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| a.choices.len() == 1
        && a.choices[0].title == "Formatting provider test");
    key(cx, "enter");
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().text.as_ref()
            == "// formatted\nlet x = 1; let y = 2;\n"
    );
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified range and document formatting, reverse selection tracking and single-step undo."
    );

    let selection_file = root.join("select.js");
    fs::write(&selection_file, "/*🐈*/ wrap(value);\n").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&selection_file, Some(column(14)), w, cx));
        })
        .unwrap();
    let selected = |a: &Workbench, cx: &App| a.tabs[a.active].doc().unwrap().current_selection(cx);
    key(cx, "ctrl-cmd-shift-right");
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (column(12), column(17)));
    key(cx, "ctrl-cmd-shift-right");
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (column(11), column(18)));
    view.read_with(cx, |a, _| a.execute("test.expandSelection"));
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (column(7), column(18)));
    for _ in 0..3 {
        key(cx, "ctrl-cmd-shift-left");
    }
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (column(14), column(14)));
    key(cx, "right");
    key(cx, "ctrl-cmd-shift-left");
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (column(15), column(15)));
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified nested selection ranges, keyboard and extension commands, shrink and cursor reset."
    );

    // Measure the actual caret after both labels. Hints affect layout but
    // must leave the text and its UTF-16 coordinates completely unchanged.
    let inlays = root.join("inlays.js");
    let source = "/*🐈*/ const size = scale(42);\n";
    fs::write(&inlays, source).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&inlays, Some(column(30)), w, cx));
        })
        .unwrap();
    let caret_x = |cx: &mut gpui::AsyncApp| {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.text.as_ref(), source);
            assert_eq!(doc.current_selection(cx), (column(30), column(30)));
            assert!(!doc.dirty());
            f32::from(
                doc.editor
                    .read(cx)
                    .prepaint_caret_geometry()
                    .unwrap()
                    .cursor_bounds()
                    .left(),
            )
        })
    };
    let base = caret_x(cx);
    let mut previous = base;
    for (command, snapshot) in [
        ("", "inlay-hints"),
        ("test.changeInlays", "inlay-hints-changed"),
        ("test.removeInlays", ""),
    ] {
        if !command.is_empty() {
            view.read_with(cx, |a, _| a.execute(command));
        }
        let mut current = previous;
        for _ in 0..90 {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            current = caret_x(cx);
            if (current - previous).abs() > 2.0 {
                break;
            }
        }
        if snapshot.is_empty() {
            assert!((current - base).abs() < 1.0);
        } else {
            draw(cx, snapshot);
            assert!(
                current > base + 50. && (current - previous).abs() > 2.,
                "{snapshot}: {base} {previous} {current}"
            );
        }
        previous = current;
    }
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!("Verified inlay layout, refresh and disposal without text or selection changes.");

    let occurrences = root.join("highlights.js");
    fs::write(&occurrences, "let count = 1;\n/*🐈*/ count += count;\n").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&occurrences, Some(column(5)), w, cx));
        })
        .unwrap();
    draw(cx, "");
    let marks = |a: &Workbench, cx: &App| {
        a.tabs[a.active]
            .doc()
            .unwrap()
            .occurrences
            .as_ref()
            .map(|layer| layer.get_ranges(cx))
            .unwrap_or_default()
    };
    wait_for!(|a: &Workbench, cx: &App| marks(a, cx) == [4..9, 24..29, 33..38]);
    draw(cx, "symbol-highlights");
    let second = Pos {
        line: 1,
        character: 7,
    };
    let third = Pos {
        line: 1,
        character: 16,
    };
    key(cx, "f7");
    view.read_with(cx, |app, cx| {
        assert_eq!(selected(app, cx), (second, second))
    });
    view.read_with(cx, |a, _| a.execute("test.nextHighlight"));
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (third, third));
    key(cx, "f7");
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (column(4), column(4)));
    key(cx, "shift-f7");
    wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == (third, third));
    key(cx, "left");
    wait_for!(|a: &Workbench, cx: &App| marks(a, cx).is_empty());
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified UTF-16 symbol highlights, F7 and Shift-F7 wrapping, extension commands and clearing."
    );

    // Check the composed GPUI image. A provider reply alone doesn't prove
    // that the decorator appeared or disappeared in the editor.
    let frame = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.render_to_image().unwrap()
            })
            .unwrap()
    };
    let colors = root.join("colors.js");
    let source = "/*🐈*/ const palette = [\"#ff6633\", \"#33bbff\"];\n";
    fs::write(&colors, source).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            // Otherwise the usual colors take the place of the extension's.
            let key = "editor.defaultColorDecorators";
            app.write_preference(false, key, json!("never"), cx)
                .unwrap();
            assert!(app.open_file(&colors, Some(column(8)), w, cx));
        })
        .unwrap();
    for show in [true, false] {
        if !show {
            view.read_with(cx, |a, _| a.execute("test.removeColors"));
        }
        let mut counts = [0; 2];
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let image = frame(cx);
            counts = [[255, 102, 51], [51, 187, 255]]
                .map(|target| image.pixels().filter(|p| p.0[..3] == target).count());
            if counts.iter().all(|&n| (n > 100) == show) {
                break;
            }
        }
        if show {
            draw(cx, "document-colors");
        }
        assert!(
            counts.iter().all(|&n| (n > 100) == show),
            "color decorations {show}: {counts:?}"
        );
        view.read_with(cx, |a, cx| {
            let doc = a.tabs[a.active].doc().unwrap();
            assert_eq!(doc.text.as_ref(), source);
            assert!(!doc.dirty());
            assert_eq!(doc.current_selection(cx), (column(8), column(8)));
        });
    }
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!("Verified document color rendering and disposal after a UTF-16 surrogate pair.");

    let tokens = root.join("tokens.js");
    let source = "const value = scale(42);\n";
    fs::write(&tokens, source).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            // The usual comments are as gray as the edges of plain letters.
            let colors = json!({"strings":"#ff6633", "comments":"#33bbff"});
            app.write_preference(false, "editor.tokenColorCustomizations", colors, cx)
                .unwrap();
            assert!(app.open_file(&tokens, Some(column(0)), w, cx));
        })
        .unwrap();

    // Look only inside the two identifiers. The fixture swaps the semantic
    // roles on a change event without editing the buffer.
    for (command, expected, snapshot) in [
        ("", [1, 2], "semantic-tokens"),
        (
            "test.changeSemanticTokens",
            [2, 1],
            "semantic-tokens-refresh",
        ),
        (
            "test.removeSemanticTokens",
            [0, 0],
            "semantic-tokens-removed",
        ),
    ] {
        if !command.is_empty() {
            view.read_with(cx, |a, _| a.execute(command));
        }
        let mut actual = [0; 2];
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let image = frame(cx);
            let scale = handle
                .update(cx, |_, w, _| {
                    image.width() as f32 / f32::from(w.viewport_size().width)
                })
                .unwrap();
            actual = view.read_with(cx, |app, cx| {
                use gpui_kit::component::ActiveTheme as _;
                let syntax = &cx.theme().highlight_theme.style.syntax;
                let roles = ["string", "comment"].map(|name| {
                    let color = syntax.style(name).unwrap().color.unwrap();
                    let color = gpui::Rgba::from(color);
                    [color.r, color.g, color.b].map(|part| (part * 255.).round() as u8)
                });
                let doc = app.tabs[app.active].doc().unwrap();
                assert!(!doc.dirty());
                assert_eq!(doc.text.as_ref(), source);
                let editor = doc.editor.read(cx);
                [6..11, 14..19].map(|word| {
                    let b = editor.range_to_bounds(&word).unwrap();
                    let pixel = |p: gpui::Pixels| (f32::from(p) * scale) as u32;
                    for y in pixel(b.top())..pixel(b.bottom()) {
                        for x in pixel(b.left())..pixel(b.right()) {
                            let [r, g, b, _] = image.get_pixel(x, y).0;
                            // ClearType produces red and green edge pixels
                            // even on plain gray text. Match the actual string
                            // and comment colors of the theme in the glyphs.
                            let matches = |[red, green, blue]: [u8; 3]| {
                                r.abs_diff(red) < 14
                                    && g.abs_diff(green) < 14
                                    && b.abs_diff(blue) < 14
                            };
                            if let Some(role) = roles.into_iter().position(matches) {
                                return role + 1;
                            }
                        }
                    }
                    0
                })
            });
            if actual == expected {
                break;
            }
        }
        draw(cx, snapshot);
        assert_eq!(actual, expected, "semantic colors {snapshot}");
    }
    view.update(cx, |app, cx| {
        app.write_setting(false, &["editor.tokenColorCustomizations"], None, cx)
            .unwrap();
    });
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!("Verified native semantic colors, provider refresh and syntax restoration.");

    let lenses = root.join("lenses.js");
    let source = "function greet() {}\n";
    fs::write(&lenses, source).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&lenses, Some(column(0)), w, cx));
        })
        .unwrap();
    draw(cx, "");
    wait_for!(|a: &Workbench, _: &App| a.lenses.has_title("Select greet"));
    draw(cx, "code-lenses");
    let (x, y) = view.read_with(cx, |a, cx| {
        let editor = a.tabs[a.active].doc().unwrap().editor.read(cx);
        assert!(editor.display_map().is_spacer_row(0));
        assert!(!editor.display_map().is_spacer_row(1));
        let pos = editor.range_to_bounds(&(0..0)).unwrap();
        (
            f32::from(pos.left()),
            f32::from(pos.top() - editor.line_height().unwrap() / 2.),
        )
    });
    // Another extension can start just now, and all lenses are asked for again.
    for (at, expected) in [(20., (9, 14)), (92., (19, 19))] {
        let expected = (column(expected.0), column(expected.1));
        for _ in 0..8 {
            wait_for!(|a: &Workbench, _: &App| a.lenses.has_title("Select greet"));
            click(cx, x + at, y);
            for _ in 0..25 {
                draw(cx, "");
                if view.read_with(cx, |a, cx| selected(a, cx)) == expected {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            if view.read_with(cx, |a, cx| selected(a, cx)) == expected {
                break;
            }
        }
        wait_for!(|a: &Workbench, cx: &App| selected(a, cx) == expected);
    }
    view.read_with(cx, |a, _| a.execute("test.changeLenses"));
    for _ in 0..60 {
        draw(cx, "");
        if view.read_with(cx, |a, _| a.lenses.has_title("Select function name")) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    view.read_with(cx, |a, _| {
        assert!(a.lenses.has_title("Select function name"));
        a.execute("test.removeLenses");
    });
    wait_for!(|a: &Workbench, _: &App| !a.lenses.has_title("Select function name"));
    draw(cx, "");
    view.read_with(cx, |a, cx| {
        let doc = a.tabs[a.active].doc().unwrap();
        assert!(!doc.editor.read(cx).display_map().is_spacer_row(0));
        assert_eq!(doc.text.as_ref(), source);
        assert!(!doc.dirty());
    });
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified clickable CodeLens actions, command arguments, shared rows, refresh and removal."
    );

    // Use the actual GPUI preview, not just a pending host response.
    let inline = root.join("inline.js");
    let source = "he\nmulti\nsnip\nend\n";
    fs::write(&inline, source).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&inline, Some(column(2)), w, cx));
        })
        .unwrap();
    let ghost = |app: &Workbench, cx: &App| {
        use gpui_kit::component::input::{EditorMode, InputModeKind};
        let editor = &app.tabs[app.active].doc().unwrap().editor;
        let state = editor.read(cx);
        if EditorMode::has_inline_completion(state) {
            app.inline
                .preview(editor.entity_id(), state.cursor())
                .unwrap()
                .to_owned()
        } else {
            String::new()
        }
    };
    key(cx, "l");
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "loWorld()");
    draw(cx, "inline-suggestion");
    key(cx, "alt-]");
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "pMe()");
    key(cx, "alt-[");
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "loWorld()");
    key(cx, "escape");
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx).is_empty()
        && a.tabs[a.active].doc().unwrap().text.starts_with("hel\n"));
    view.read_with(cx, |a, _| a.execute("test.triggerInline"));
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "loWorld()");
    key(cx, "cmd-right");
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "()"
        && selected(a, cx) == (column(10), column(10))
        && a.tabs[a.active]
            .doc()
            .unwrap()
            .text
            .starts_with("helloWorld\n")
        && !a.output.iter().any(|s| s.starts_with("Inline accepted ")));
    key(cx, "tab");
    wait_for!(
        |a: &Workbench, cx: &App| selected(a, cx) == (column(12), column(12))
            && a.tabs[a.active]
                .doc()
                .unwrap()
                .text
                .starts_with("helloWorld()\n")
            && a.output.iter().any(|s| s == "Inline accepted helloWorld()")
    );
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
        .doc()
        .unwrap()
        .text
        .starts_with("helloWorld\n"));
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active].doc().unwrap().text.starts_with("hel\n"));
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());

    let trigger_at = |cx: &mut gpui::AsyncApp, line, character| {
        view.downgrade()
            .update_in(cx, |app, _, cx| {
                let pos = Pos { line, character };
                app.set_selection(app.active, pos, pos, cx);
            })
            .unwrap();
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("inline.trigger"), w, cx))
            .unwrap();
    };
    let row_y = |cx: &mut gpui::AsyncApp, line| {
        draw(cx, "");
        view.read_with(cx, |a, cx| {
            let editor = a.tabs[a.active].doc().unwrap().editor.read(cx);
            f32::from(editor.row_bounds(line).unwrap().top())
        })
    };
    let before = row_y(cx, 2);
    trigger_at(cx, 1, 5);
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "ple {\n  run();\n}");
    draw(cx, "inline-multiline");
    assert!((row_y(cx, 2) - before - 40.).abs() < 1.);
    key(cx, "left");
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx).is_empty());
    assert!((row_y(cx, 2) - before).abs() < 1.);
    trigger_at(cx, 1, 5);
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "ple {\n  run();\n}");
    draw(cx, "");
    let hover = view.read_with(cx, |app, cx| {
        let state = app.tabs[app.active].doc().unwrap().editor.read(cx);
        let geo = state.prepaint_caret_geometry().unwrap();
        let p = geo.cursor_bounds();
        gpui::point(p.right() + px(8.), p.top() + geo.scroll_offset().y + px(8.))
    });
    handle
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                    position: hover,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.inline.toolbar_visible());
    draw(cx, "inline-toolbar");
    let b = view.read_with(cx, |a, cx| a.inline_toolbar_bounds(cx).unwrap());
    click(cx, f32::from(b.right()) - 46., f32::from(b.top()) + 15.);
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "  run();\n}"
        && a.tabs[a.active]
            .doc()
            .unwrap()
            .text
            .starts_with("he\nmultiple {\n\nsnip"));
    view.read_with(cx, |a, _| a.execute("test.inlineLine"));
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "}"
        && a.tabs[a.active]
            .doc()
            .unwrap()
            .text
            .starts_with("he\nmultiple {\n  run();\n\nsnip"));
    key(cx, "escape");
    key(cx, "cmd-z");
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    println!(
        "Verified partial inline words, hover toolbar, successive lines, retained command and per-step undo."
    );
    trigger_at(cx, 2, 4);
    wait_for!(|a: &Workbench, cx: &App| ghost(a, cx) == "pet(value)");
    key(cx, "tab");
    wait_for!(|a: &Workbench, cx: &App| {
        let doc = a.tabs[a.active].doc().unwrap();
        doc.snippet.is_some() && doc.editor.read(cx).selected_text() == "value"
    });
    key(cx, "tab");
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    assert_eq!(fs::read_to_string(&inline).unwrap(), source);
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified automatic and manual inline suggestions, cycling, Escape, Tab, follow-up commands, multiline layout, snippets and undo."
    );

    let replace = root.join("replace.js");
    fs::write(&replace, "consolee").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&replace, Some(column(3)), w, cx));
        })
        .unwrap();
    for (stroke, expected) in [
        ("enter", "consolesolee"),
        ("shift-enter", "console"),
        ("shift-tab", "console"),
        ("", "console"),
    ] {
        view.update(cx, |app, cx| {
            app.set_selection(app.active, column(3), column(3), cx)
        });
        key(cx, "ctrl-space");
        wait_for!(|a: &Workbench, _: &App| a
            .completion
            .menu()
            .is_some_and(|menu| menu.selected > Some(0))
            && a.completion
                .focused()
                .is_some_and(|item| item.data.label == "console"));
        if stroke.is_empty() {
            view.read_with(cx, |app, _| {
                app.execute("acceptAlternativeSelectedSuggestion")
            });
        } else {
            if stroke == "shift-enter" {
                draw(cx, "preselected-completion");
            }
            key(cx, stroke);
        }
        wait_for!(
            |a: &Workbench, cx: &App| a.tabs[a.active].doc().unwrap().text.as_ref() == expected
                && selected(a, cx) == (column(7), column(7))
                && a.completion.menu().is_none()
        );
        key(cx, "cmd-z");
        wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    }
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.active == 1);
    println!(
        "Verified provider preselection, insert and replace modes, Shift+Enter, Shift+Tab, extension commands and undo."
    );

    // Split main.rs from the toolbar, then close its left view so notes.txt
    // and main.rs are both visible for the independent editor checks below.
    click(cx, 1135., 52.);
    wait_for!(|a: &Workbench, _: &App| a.groups.len() == 2
        && a.tabs.len() == 3
        && a.groups.focused() == 1);
    key(cx, "cmd-1");
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[a.active].title() == "main.rs" && a.groups.focused() == 0
    );
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2);
    key(cx, "cmd-2");
    wait_for!(|a: &Workbench, _: &App| a.groups.split()
        && a.groups.focused() == 1
        && a.active == 1);
    draw(cx, "split");
    view.read_with(cx, |a, _| a.execute("test.liveGroups"));
    wait_for!(|a: &Workbench, _: &App| {
        a.output.iter().any(|s| s.contains(r#"Live groups {"groups":[[1,false,"notes.txt",["notes.txt"]],[2,true,"main.rs",["main.rs"]]],"visible":[[1,"notes.txt"],[2,"main.rs"]],"active":"main.rs"}"#))
    });
    click(cx, 460., 102.);
    wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 0 && a.active == 0);
    let original = view.read_with(cx, |a, _| a.tabs[0].doc().unwrap().text.clone());
    key(cx, "q");
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text != original && !a.tabs[1].dirty()
    );
    key(cx, "cmd-z");
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text == original && a.tabs[0].dirty()
    );
    key(cx, "cmd-2");
    wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 1);
    key(cx, "cmd-1");
    wait_for!(|a: &Workbench, _: &App| a.groups.focused() == 0);
    view.read_with(cx, |a, _| a.execute("test.liveGroups"));
    wait_for!(|a: &Workbench, _: &App| {
        a.output.iter().any(|s| s.contains(r#"Live groups {"groups":[[1,true,"notes.txt",["notes.txt"]],[2,false,"main.rs",["main.rs"]]],"visible":[[1,"notes.txt"],[2,"main.rs"]],"active":"notes.txt"}"#))
    });
    key(cx, "cmd-2");
    drag(cx, 740., 240., 630., 240.);
    wait_for!(|a: &Workbench, _: &App| (a.groups.layout.root().1 - 0.375).abs() < 0.01);
    draw(cx, "split-resized");
    let decorate = |cx: &mut gpui::AsyncApp, action: &str| {
        view.read_with(cx, |a, _| {
            a.send(json!({"type":"command","id":"decorations.test","args":[action]}))
        })
    };
    key(cx, "cmd-1");
    decorate(cx, "rich");
    wait_for!(|a: &Workbench, _: &App| a.decorations.active_layers() == 1);
    key(cx, "cmd-2");
    decorate(cx, "rich");
    wait_for!(|a: &Workbench, _: &App| a.decorations.active_layers() == 2);
    view.downgrade()
        .update_in(cx, |a, w, cx| a.command(&Cmd("group.join"), w, cx))
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| !a.groups.split()
        && a.decorations.active_layers() == 1
        && a.active == 1);
    println!(
        "Verified two visible editors, focus, independent edits, undo, decorations, resizing and merge."
    );
    decorate(cx, "line");
    decorate(cx, "rich");
    wait_for!(|a: &Workbench, _: &App| a.decorations.active_layers() == 2);
    draw(cx, "decorations");
    decorate(cx, "empty");
    decorate(cx, "dispose");
    wait_for!(|a: &Workbench, _: &App| a.decorations.active_layers() == 0);
    println!("Verified range and line decorations, clearing and disposal.");
    view.read_with(cx, |a, _| a.execute("test.showBeside"));
    wait_for!(|a: &Workbench, _: &App| a.active == 1
        && a.groups.selected(1) == Some(2)
        && a.tabs[2].title() == "Cargo.toml"
        && a.output
            .iter()
            .any(|s| s.contains("Opened beside ") && s.contains("Cargo.toml")));
    handle
        .update(cx, |_, w, cx| {
            let focus = view.read(cx).tabs[1].doc().unwrap().editor.focus_handle(cx);
            assert!(focus.is_focused(w));
        })
        .unwrap();
    draw(cx, "show-beside");
    key(cx, "cmd-2");
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| !a.groups.split() && a.active == 1 && a.tabs.len() == 2);
    view.read_with(cx, |a, _| a.execute("test.panelBeside"));
    wait_for!(|a: &Workbench, _: &App| a.active == 1
        && a.groups.selected(1) == Some(2)
        && matches!(a.tabs[2], Tab::Web(_))
        && a.output
            .iter()
            .any(|s| s.contains("Beside panel [2,true,false]")));
    draw(cx, "panel-beside");
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|line| line.starts_with("Beside viewport ")));
    key(cx, "cmd-2");
    wait_for!(|a: &Workbench, _: &App| a.active == 2
        && a.output
            .iter()
            .any(|s| s.contains("Beside panel [2,true,true]")));
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| !a.groups.split() && a.active == 1 && a.tabs.len() == 2);
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("workbench.action.moveEditorToRightGroup"), w, cx)
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.groups.split() && a.active == 1);
    view.downgrade()
        .update_in(cx, |a, w, cx| a.command(&Cmd("group.move"), w, cx))
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| !a.groups.split() && a.active == 1);
    println!(
        "Verified ViewColumn.Beside, preserveFocus, webview visibility, tab movement and group collapse."
    );
    view.read_with(cx, |app, _| app.execute("test.theme"));
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|s| s.contains("Theme kind 2")));
    key(cx, "cmd-k");
    key(cx, "cmd-t");
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Themes)));
    draw(cx, "theme-picker");
    for ch in ["p", "a", "p", "e", "r"] {
        key(cx, ch);
    }
    key(cx, "enter");
    wait_for!(
        |a: &Workbench, cx: &App| theme::palette(cx).editor == 0xfffaf0
            && a.output.iter().any(|s| s.contains("Theme kind 1"))
    );
    draw(cx, "paper");
    key(cx, "cmd-k");
    key(cx, "cmd-t");
    for ch in ["d", "a", "r", "k", "space", "2", "enter"] {
        key(cx, ch);
    }
    wait_for!(|_: &Workbench, cx: &App| theme::palette(cx).editor == 0x121314);
    println!(
        "Verified color theme selection, syntax and workbench colors, extension API events and default restoration."
    );
    // Seed an override so the smoke test never writes to the user profile.
    view.update(cx, |a, cx| {
        a.set_preference(true, "workbench.iconTheme", json!(""), cx)
    });
    let open_icons = |cx: &mut gpui::AsyncApp| {
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                assert!(a.settings.workspace.get("workbench.iconTheme").is_some());
                a.command(&Cmd("workbench.action.selectIconTheme"), w, cx);
            })
            .unwrap();
    };
    open_icons(cx);
    wait_for!(|a: &Workbench, _: &App| a.choices.iter().any(|c| c.title == "Inspector Icons"));
    for ch in ["i", "n", "s", "p"] {
        key(cx, ch);
    }
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.file_icons.has_file(&file));
    // GPUI decodes images asynchronously. Verify the selected SVG actually
    // reached the composed frame before checking the picker and reset.
    let mut painted = false;
    for _ in 0..20 {
        if frame(cx)
            .pixels()
            .filter(|p| p.0[..3] == [54, 214, 159])
            .take(100)
            .count()
            == 100
        {
            painted = true;
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
    }
    assert!(painted, "The selected green file icons did not render");
    assert_eq!(
        settings::Settings::load(&workspace::Project::single(root.clone()), true)
            .unwrap()
            .workspace["workbench.iconTheme"],
        "smoke-inspector"
    );
    open_icons(cx);
    wait_for!(|a: &Workbench, _: &App| a
        .choices
        .get(a.selected)
        .is_some_and(|c| c.title == "Inspector Icons"));
    draw(cx, "file-icon-theme-picker");
    for ch in ["n", "o", "n", "e"] {
        key(cx, ch);
    }
    key(cx, "enter");
    wait_for!(
        |a: &Workbench, _: &App| a.active_file_icons().is_none() && !a.file_icons.has_file(&file)
    );
    open_icons(cx);
    for ch in ["s", "i", "m", "p", "l", "e", "enter"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| a.active_file_icons() == Some(""));
    println!("Verified file icon theme selection, persisted settings, active choice and reset.");
    view.read_with(cx, |app, _| app.execute("test.view.focus"));
    wait_for!(|a: &Workbench, _: &App| a.view_page("test.view").is_some());
    wait_for!(|a: &Workbench, _: &App| a
        .secondary
        .views
        .iter()
        .any(|v| v.view_id == "test.secondary"));
    key(cx, "cmd-alt-b");
    wait_for!(|a: &Workbench, _: &App| a.secondary.visible && a.secondary_pane().is_some());
    draw(cx, "");
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|s| s.contains("Secondary view connected")));
    let secondary_id = view.read_with(cx, |a, _| {
        assert!(a.on_screen("test.view") && a.side_visible(Sidebar::Explorer));
        let pane = a.secondary_pane().unwrap();
        assert_eq!(pane.description.as_deref(), Some("Workspace"));
        assert_eq!(pane.badge.as_ref().unwrap().value, 3);
        pane.id.clone()
    });
    draw(cx, "secondary-badge");
    key(cx, "cmd-alt-b");
    wait_for!(|a: &Workbench, _: &App| !a.secondary.visible
        && a.output
            .iter()
            .any(|s| s.contains("Secondary visible false")));
    view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":"test.setViewBadge","args":[7,"7 pending items","Updated"]}))
    });
    wait_for!(|a: &Workbench, _: &App| !a.secondary.visible && a.secondary_badge_count() == 7);
    draw(cx, "secondary-badge-hidden");
    view.read_with(cx, |a, _| a.execute("test.openSidebar"));
    wait_for!(|a: &Workbench, _: &App| a.secondary.visible
        && a.secondary_pane().is_some_and(|p| p.id == secondary_id));
    view.read_with(cx, |a, _| {
        let pane = a.secondary_pane().unwrap();
        assert_eq!(pane.description.as_deref(), Some("Updated"));
        assert_eq!(pane.badge.as_ref().unwrap().tooltip, "7 pending items");
        a.execute("test.setViewBadge");
    });
    wait_for!(|a: &Workbench, _: &App| a.secondary.visible
        && a.secondary_pane()
            .is_some_and(|p| p.id == secondary_id && p.badge.is_none() && p.description.is_none()));
    println!("Verified webview badges and descriptions on initial load, hidden update and clear.");
    key(cx, "cmd-alt-b");
    wait_for!(|a: &Workbench, _: &App| !a.secondary.visible);
    println!(
        "Verified independent secondary webview, messaging, toggle, and retained command reveal."
    );
    draw(cx, "");
    // Earlier editing scenarios invalidated the activation-time marker.
    // Ask the real provider for a fresh publication on the same document.
    view.read_with(cx, |app, _| app.execute("test.refreshMarker"));
    wait_for!(|a: &Workbench, _: &App| a.problems.len() == 1
        && a.problems[0].model_version_id == Some(a.tabs[a.active].doc().unwrap().version));
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(doc.editor.read(cx).diagnostics().unwrap().len(), 1);
    });
    key(cx, "cmd-shift-x");
    draw(cx, "extensions");
    // Real pointer events over the installed VSIX and session directory rows.
    let tab_count = view.read_with(cx, |a, _| a.tabs.len());
    let click_extension_row = |cx: &mut gpui::AsyncApp, shelf, id: &str| {
        view.update(cx, |app, _| extension_views_probe::reveal(app, shelf, id));
        draw(cx, "");
        let (x, y) = view.read_with(cx, |app, _| extension_views_probe::place(app, shelf));
        click(cx, x, y);
    };
    use gallery::shelves::Shelf;
    click_extension_row(cx, Shelf::Installed, "code-gpui.workbench-extension");
    wait_for!(
        |a: &Workbench, _: &App| a.previewing("code-gpui.workbench-extension", true)
            && matches!(&a.tabs[a.active], Tab::Extension(page) if matches!(page.state, details::PageState::Ready{..}))
    );
    draw(cx, "");
    wait_for!(
        |a: &Workbench, cx: &App| matches!(&a.tabs[a.active], Tab::Extension(page)
            if matches!(&page.state, details::PageState::Ready{readme:Some(text), icon:Some(_), ..}
                if !text.read(cx).rendered_text().is_empty()))
    );
    // The test view announces its visibility when Extensions takes over.
    view.update(cx, |app, cx| {
        app.toast = None;
        cx.notify();
    });
    draw(cx, "local-extension");
    view.read_with(cx, |a, cx| {
        let Tab::Extension(page) = &a.tabs[a.active] else {
            unreachable!()
        };
        let details::PageState::Ready {
            readme: Some(readme),
            images,
            ..
        } = &page.state
        else {
            unreachable!()
        };
        assert_eq!(images.len(), 1);
        assert!(images.contains_key(&gpui::SharedUri::from("./art/icon.png")));
        let rendered = readme.read(cx).rendered_text();
        let text = rendered.as_str();
        assert!(
            text.contains("Review changes to your active document. ↗"),
            "{text}"
        );
        assert!(
            text.contains("to undo the edit.") && text.contains("span <sub> stays literal."),
            "{text}"
        );
        assert!(
            !text.contains("<img") && !text.contains("</sub>") && !text.contains("neverShow"),
            "{text}"
        );
    });
    println!("Verified packaged icon, README PNG, remote image link, inert HTML and literal code.");
    click_extension_row(cx, Shelf::Session, "code-gpui.paper-theme");
    wait_for!(
        |a: &Workbench, _: &App| a.previewing("code-gpui.paper-theme", true)
            && matches!(&a.tabs[a.active], Tab::Extension(page) if matches!(page.state, details::PageState::Ready{..}))
    );
    view.read_with(cx, |a, _| {
        assert_eq!(a.tabs.len(), tab_count + 1);
        assert!(a.gallery.installing.is_none());
    });
    // The tenth loaded extension stays in view even when the preceding
    // extensions contribute many commands to the Command Palette.
    click_extension_row(cx, Shelf::Session, "test.secondary-fixture");
    wait_for!(
        |a: &Workbench, _: &App| a.previewing("test.secondary-fixture", true)
            && matches!(&a.tabs[a.active], Tab::Extension(page) if matches!(page.state, details::PageState::Ready{..}))
    );
    draw(cx, "secondary-action");
    click(cx, 475., 171.);
    wait_for!(|a: &Workbench, _: &App| a.secondary.visible
        && a.secondary_pane().is_some_and(|p| p.id == secondary_id));
    // The two buttons of the view come before those that close and maximize it.
    draw(cx, "secondary-toolbar");
    click(cx, 1085., 52.);
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|s| s.contains("Session history requested")));
    click(cx, 1110., 52.);
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|s| s.contains("New session requested")));
    println!("Verified the history and add icons dispatch their extension commands.");
    key(cx, "cmd-alt-b");
    wait_for!(|a: &Workbench, _: &App| !a.secondary.visible);
    println!("Verified Open in Side Bar from extension details.");
    let expected = view.read_with(cx, |a, _| {
        a.execute("test.liveTabs");
        let tabs = a
            .tabs
            .iter()
            .enumerate()
            .map(|(ix, tab)| json!([tab.title(), ix == a.active, tab.dirty()]))
            .collect::<Vec<_>>();
        format!("Live tabs {}", json!(tabs))
    });
    wait_for!(|a: &Workbench, _: &App| a.output.contains(&expected));
    view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":"test.liveTabs","args":["closeActive"]}))
    });
    wait_for!(|a: &Workbench, _: &App| a.output.iter().any(|line| line == "Tab closed true"));
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == tab_count);
    println!("Verified live tab labels, dirty state, active tab and extension-requested close.");
    let selected_picks = |a: &Workbench, _: &App| {
        a.picker
            .as_ref()
            .and_then(Picker::checked)
            .map(|checked| checked.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default()
    };
    view.read_with(cx, |a, _| a.execute("uiTest.pick"));
    wait_for!(|a: &Workbench, cx: &App| selected_picks(a, cx) == [0, 3]);
    // No row is active before a key goes there.
    key(cx, "down");
    key(cx, "space");
    key(cx, "b");
    wait_for!(|a: &Workbench, _: &App| a.choices.len() == 1 && a.choices[0].title == "Beta");
    key(cx, "down");
    key(cx, "space");
    wait_for!(|a: &Workbench, cx: &App| selected_picks(a, cx) == [2, 3]);
    draw(cx, "quick-pick-many");
    key(cx, "enter");
    wait_for!(
        |a: &Workbench, _: &App| a.picker.is_none() && a.output.iter().any(|s| s.contains("[2,3]"))
    );
    view.read_with(cx, |a, _| a.execute("uiTest.pick"));
    wait_for!(|a: &Workbench, cx: &App| selected_picks(a, cx) == [0, 3]);
    key(cx, "escape");
    wait_for!(|a: &Workbench, _: &App| a.picker.is_none()
        && a.output.iter().any(|s| s.contains("pick dismissed")));
    println!(
        "Verified multi-select quick picks, initial checks, filtering, confirmation and cancellation."
    );
    view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":"uiTest.progress","args":["wait"]}))
    });
    wait_for!(|a: &Workbench, _: &App| a
        .progress
        .values()
        .any(|p| p.cancellable && p.message == "Waiting"));
    draw(cx, "extension-progress");
    view.read_with(cx, |a, _| {
        a.send(json!({"type":"cancelProgress","id":a.progress.values().next().unwrap().id}))
    });
    wait_for!(|a: &Workbench, _: &App| a.progress.is_empty()
        && a.output.iter().any(|s| s.contains("cancelled")));
    view.read_with(cx, |a, _| a.execute("test.diff"));
    wait_for!(
        |a: &Workbench, cx: &App| a.diff_uri() == Some("_test_right:/sample.js")
            && a.editor_title_actions(500., 0, cx).len() == 2
    );
    draw(cx, "diff");
    click(cx, 1110., 52.);
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|s| s.contains("Accepted _test_right:/sample.js")));
    click(cx, 1135., 52.);
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|s| s.contains("Rejected _test_right:/sample.js")));
    view.read_with(cx, |a, _| a.execute("test.inspectDiff"));
    wait_for!(|a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|s| s.contains("new text") && s.contains("_test_left:/sample.js")));
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == tab_count && a.diff_uri().is_none());
    println!(
        "Verified a virtual diff tab, active editor contents and both extension review buttons."
    );
    key(cx, "cmd-shift-x");
    key(cx, "x");
    wait_for!(|a: &Workbench, cx: &App| a.gallery.term(cx) == "x" && a.gallery.searching);
    key(cx, "escape");
    wait_for!(|a: &Workbench, cx: &App| a.gallery.term(cx).is_empty() && !a.gallery.searching);
    if std::env::var_os("CODE_GPUI_LIVE_REGISTRY").is_some() {
        for ch in ["c", "l", "a", "n", "g", "d"] {
            key(cx, ch);
        }
        for _ in 0..300 {
            if view.read_with(cx, |a, _| !a.gallery.searching) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        view.read_with(cx, |a, cx| {
            assert_eq!(a.gallery.term(cx), "clangd");
            assert!(
                !a.gallery.results.is_empty(),
                "Registry search failed: {:?}",
                a.gallery.error
            );
        });
        // Dismiss any remaining notifications from the extension fixtures.
        view.update(cx, |app, cx| {
            app.toast = None;
            cx.notify();
        });
        draw(cx, "gallery");
        let clangd = "llvm-vs-code-extensions.vscode-clangd";
        let old_width = view.update(cx, |app, cx| {
            cx.notify();
            std::mem::replace(&mut app.sidebar_width, 420.)
        });
        view.read_with(cx, |app, _| assert_eq!(app.gallery.results[0].id, clangd));
        click(cx, 142., 173.);
        wait_for!(|a: &Workbench, _: &App| a.previewing(clangd, false));
        for _ in 0..300 {
            if view.read_with(cx, |a, _| {
                matches!(&a.tabs[a.active], Tab::Extension(page)
                if !matches!(page.state, details::PageState::Loading{..}))
            }) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        draw(cx, "");
        wait_for!(
            |a: &Workbench, cx: &App| matches!(&a.tabs[a.active], Tab::Extension(page)
            if matches!(&page.state, details::PageState::Ready{readme:Some(text), ..}
                if !text.read(cx).rendered_text().is_empty()))
        );
        view.read_with(cx, |a, _| {
            assert_eq!(a.tabs.len(), tab_count + 1);
            assert!(a.gallery.installing.is_none() && !a.is_installed(clangd));
        });
        draw(cx, "extension-details");
        click_extension(cx, "Extension Info");
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active], Tab::Extension(page) if page.section==details::Section::Info)
        );
        draw(cx, "extension-info");
        click_extension(cx, "Details");
        wait_for!(
            |a: &Workbench, _: &App| matches!(&a.tabs[a.active], Tab::Extension(page) if page.section==details::Section::Details)
        );
        view.update(cx, |app, cx| {
            app.sidebar_width = old_width;
            cx.notify();
        });
        key(cx, "cmd-w");
        wait_for!(|a: &Workbench, _: &App| a.tabs.len() == tab_count);
        key(cx, "cmd-shift-x");
        key(cx, "escape");
        wait_for!(
            |a: &Workbench, cx: &App| a.gallery.term(cx).is_empty() && a.gallery.results.is_empty()
        );
        println!(
            "Verified live Open VSX search and opening the clangd README without installing it."
        );
    }
    key(cx, "cmd-shift-f");
    for ch in ["w", "o", "r", "k", "b", "e", "n", "c", "h"] {
        key(cx, ch);
    }
    wait_for!(|a: &Workbench, _: &App| !a.search.matches.is_empty());
    draw(cx, "search");
    let search_path = root.join("replace-demo.txt");
    fs::write(&search_path, "value_4 value_7\n").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&search_path, None, w, cx))
        .unwrap();
    key(cx, "cmd-shift-h");
    wait_for!(|a: &Workbench, _: &App| a.search.replacing);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.search.regex = true;
            app.search.filters = true;
            app.search
                .query
                .update(cx, |q, cx| q.set_value(r"value_(\d)", w, cx));
            app.search
                .include
                .update(cx, |q, cx| q.set_value("replace-demo.txt", w, cx));
            app.search
                .replacement
                .update(cx, |q, cx| q.set_value("item_$1", w, cx));
            app.run_search(cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.search.matches.len() == 2);
    draw(cx, "replace-in-files");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.search.matches[0].replacement.as_deref(), Some("item_4"));
            app.apply_matches(None, w, cx);
        })
        .unwrap();
    // The search field gets the keys back at the end.
    wait_for!(|a: &Workbench, _: &App| !a.search.applying
        && a.index(&search_path).is_some_and(|ix| a.tabs[ix]
            .doc()
            .is_some_and(|doc| !doc.dirty() && doc.text.as_ref() == "item_4 item_7\n")));
    assert_eq!(fs::read_to_string(&search_path).unwrap(), "item_4 item_7\n");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.activate(app.index(&search_path).unwrap(), w, cx);
        })
        .unwrap();
    key(cx, "cmd-z");
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
        .doc()
        .is_some_and(|doc| doc.dirty() && doc.text.as_ref() == "value_4 value_7\n"));
    key(cx, "cmd-s");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.index(&search_path).is_none());
    println!("Verified workspace capture previews, replacement in a saved tab and undo.");
    key(cx, "cmd-p");
    wait_for!(|a: &Workbench, _: &App| !a.choices.is_empty());
    key(cx, "escape");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Explorer, w, cx);
            app.remove(1, w, cx);
            app.remove(0, w, cx);
        })
        .unwrap();
    draw(cx, "welcome");
    super::debug_smoke::exercise(handle, &view, &root, cx).await;
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/tasks.json"),
        json!({"version":"2.0.0", "tasks":[{
            "label":"Prepare sample","type":"process","hide":true,
            "command":"node","args":["-e", "console.log('Preparation complete')"]
        },{
            "label":"Build sample","type":"process","group":"build",
            "dependsOn":"Prepare sample", "problemMatcher":{"base":"$gcc","fileLocation":"search"},
            "command":"node","args":["-e", "console.log('Build complete'); console.log('main.rs:2:3: warning: sample compiler warning')"]
        }]})
        .to_string(),
    )
    .unwrap();
    key(cx, "cmd-shift-b");
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Extension { .. })));
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tasks.reviewing().is_some());
    draw(cx, "task-review");
    view.update(cx, |app, cx| {
        let request = app.tasks.reviewing().unwrap();
        app.answer_task(request, true, cx);
    });
    wait_for!(|a: &Workbench, _: &App| a.tasks.reviewing().is_some());
    draw(cx, "task-review-final");
    view.update(cx, |app, cx| {
        let request = app.tasks.reviewing().unwrap();
        assert!(!app.tasks.contains("Preparation complete"));
        assert!(!app.tasks.contains("Build complete"));
        app.answer_task(request, true, cx);
    });
    wait_for!(|a: &Workbench, _: &App| !a.tasks.busy() && a.tasks.contains("Build complete"));
    view.read_with(cx, |app, _| {
        assert!(app.tasks.contains("Preparation complete"))
    });
    wait_for!(
        |a: &Workbench, _: &App| a.problems.iter().any(|problem| problem.path
            == root.join("src/main.rs")
            && problem.source.as_deref() == Some("gcc")
            && problem.message == "sample compiler warning"
            && problem.line == 1
            && problem.character == 2)
    );
    draw(cx, "task-output");
    view.update(cx, |app, _| app.execute("fixture.customTask"));
    wait_for!(|a: &Workbench, _: &App| a.tasks.reviewing().is_some());
    view.update(cx, |app, cx| {
        let request = app.tasks.reviewing().unwrap();
        app.answer_task(request, true, cx);
    });
    wait_for!(|a: &Workbench, _: &App| !a.tasks.busy() && a.tasks.contains("Task output"));
    wait_for!(|a: &Workbench, cx: &App| a
        .active_terminal()
        .is_some_and(|term| term.read(cx).contents().contains("Task output")));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close_terminal(w, cx))
        .unwrap();
    view.update(cx, |app, _| app.execute("fixture.pty"));
    wait_for!(|a: &Workbench, cx: &App| a
        .active_terminal()
        .is_some_and(|term| term.read(cx).contents().contains("input echo")));
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            app.show_bottom(Bottom::Terminal, window, cx);
        })
        .unwrap();
    key(cx, "x");
    wait_for!(|a: &Workbench, cx: &App| a
        .active_terminal()
        .is_some_and(|term| term.read(cx).contents().contains("input x")));
    draw(cx, "extension-terminal");
    view.update(cx, |app, _| app.execute("fixture.dispose"));
    wait_for!(|a: &Workbench, _: &App| a.active_terminal().is_none());
    view.update(cx, |app, _| app.execute("fixture.shell"));
    wait_for!(
        |a: &Workbench, cx: &App| a.active_terminal().is_some_and(|term| term
            .read(cx)
            .pid()
            .is_some()
            && term.read(cx).contents().contains("hello"))
    );
    view.update(cx, |app, _| app.execute("fixture.dispose"));
    wait_for!(|a: &Workbench, _: &App| a.active_terminal().is_none());
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            app.command(&Cmd("terminalProfile"), window, cx)
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::TerminalProfile(_))));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let index = app
                .choices
                .iter()
                .position(|row| row.title == "Extension Profiles…")
                .unwrap();
            app.choose(index, w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Extension { .. })));
    draw(cx, "terminal-profile-picker");
    key(cx, "enter");
    wait_for!(|a: &Workbench, cx: &App| a.bottom_visible
        && a.bottom == Bottom::Terminal
        && a.active_terminal()
            .is_some_and(|term| term.read(cx).contents().contains("Profile ready")));
    key(cx, "x");
    wait_for!(|a: &Workbench, cx: &App| a
        .active_terminal()
        .is_some_and(|term| term.read(cx).contents().contains("key x")));
    view.downgrade()
        .update_in(cx, |app, window, cx| app.close_terminal(window, cx))
        .unwrap();
    println!("Verified tasks, extension PTY input, process terminals and contributed profiles.");
    exercise_renderer(handle, &view, &root, cx).await;
    let notebook = root.join("notes.gpnb");
    use base64::prelude::*;
    let mut sample: Value =
        serde_json::from_str(include_str!("../../examples/notebook-extension/hello.gpnb")).unwrap();
    sample["cells"][1]["outputs"] = json!([
        [{"mime":"text/markdown","base64":BASE64_STANDARD.encode("**Notebook output** with `inline code`")}],
        [{"mime":"image/png","base64":BASE64_STANDARD.encode(crate::registry::details::TEST_PNG)}]
    ]);
    fs::write(&notebook, sample.to_string()).unwrap();
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            app.open_file(&notebook, None, window, cx);
            app.command(&Cmd("asNotebook"), window, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| matches!(a.tabs.get(a.active),
        Some(Tab::Notebook(book)) if book.has_rich_output()));
    draw(cx, "notebook-rich");
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            app.command(&Cmd("addMarkdown"), window, cx);
            app.command(&Cmd("deleteCell"), window, cx);
            app.command(&Cmd("addCode"), window, cx);
        })
        .unwrap();
    key(cx, "a");
    key(cx, "b");
    key(cx, "ctrl-enter");
    wait_for!(|a: &Workbench, _: &App| matches!(a.tabs.get(a.active),
        Some(Tab::Notebook(book)) if book.has_output("AB")));
    draw(cx, "notebook");
    key(cx, "cmd-s");
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    let data: Value = serde_json::from_slice(&fs::read(&notebook).unwrap()).unwrap();
    assert_eq!(data["cells"].as_array().unwrap().len(), 3);
    assert!(
        data["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|cell| cell["outputs"] == sample["cells"][1]["outputs"])
    );
    assert!(
        data["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|cell| cell["text"] == "ab" && cell["outputs"][0][0]["base64"] == "QUI=")
    );
    key(cx, "cmd-w");
    wait_for!(|a: &Workbench, _: &App| a.tabs.is_empty());
    println!(
        "Verified notebook reopen, cell insertion, removal, keyboard input, controller output, save and close."
    );
    exercise_custom_editors(handle, &view, &root, cx).await;

    // The extensions look for new settings every few hundred milliseconds, so
    // this one is early enough for the rename below.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.refactoring.autoSave", json!(false), cx)
            .unwrap();
    });
    let target = root.join("target #1.txt");
    let original = "\u{feff}😀 abc\r\n";
    fs::write(&target, original).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&file, Some(Pos::default()), w, cx);
        })
        .unwrap();
    key(cx, "cmd-k");
    key(cx, "cmd-i");
    wait_for!(|a: &Workbench, _: &App| a.hovers.card.is_some());
    draw(cx, "hover");
    key(cx, "escape");
    key(cx, "f12");
    let peeks = |app: &Workbench, title: &str| {
        let peek = app.peek.as_ref();
        peek.is_some_and(|peek| peek.title == title && peek.places.list.len() == 2)
    };
    wait_for!(|a: &Workbench, _: &App| peeks(a, "Definitions"));
    draw(cx, "definitions");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            // The nearest place is in this file.
            let list = &app.peek.as_ref().unwrap().places.list;
            let ix = list.iter().position(|place| place.path == target);
            app.select_reference(ix.unwrap(), w, cx);
        })
        .unwrap();
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.active_path() == Some(target.as_path()));
    view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
        assert_eq!(editor.selected_range(), 5..8);
    });
    key(cx, "cmd-w");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("editor.action.referenceSearch.trigger"), w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| peeks(a, "References"));
    draw(cx, "references");
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));
    key(cx, "f2");
    wait_for!(
        |a: &Workbench, cx: &App| a.query.read(cx).value().as_ref() == "ABC" && a.picker.is_some()
    );
    for ch in ["n", "e", "w"] {
        key(cx, ch);
    }
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs.len() == 2 && a.tabs.iter().all(Tab::dirty));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let invalid = vec![
                host::Change {
                    tab_id: None,
                    crlf: None,
                    tabstops: Vec::new(),
                    selection: None,
                    spans: Vec::new(),
                    format: None,
                    path: file.clone(),
                    version: Some(app.tabs[0].doc().unwrap().version),
                    text: "wrong".into(),
                    original: None,
                    encoding: Default::default(),
                },
                host::Change {
                    tab_id: None,
                    crlf: None,
                    tabstops: Vec::new(),
                    selection: None,
                    spans: Vec::new(),
                    format: None,
                    path: target.clone(),
                    version: Some(0),
                    text: "stale".into(),
                    original: None,
                    encoding: Default::default(),
                },
            ];
            assert!(!app.workspace_edit(invalid, w, cx));
            assert_eq!(app.tabs[0].doc().unwrap().text.as_ref(), "new 😀\n");
            assert_eq!(app.tabs[1].doc().unwrap().text.as_ref(), "😀 new\n");
            assert_eq!(fs::read_to_string(&target).unwrap(), original);
            assert_eq!(fs::read_to_string(&file).unwrap(), "ABC 😀\n");
        })
        .unwrap();
    key(cx, "cmd-.");
    wait_for!(|a: &Workbench, _: &App| a.action_list.titles().first() == Some(&"Replace new"));
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().text.as_ref() == "fix 😀\n");
    if cfg!(target_os = "macos") {
        key(cx, "cmd-alt-s");
    } else {
        key(cx, "ctrl-k");
        key(cx, "s");
    }
    wait_for!(|a: &Workbench, _: &App| a.tabs.iter().all(|t| !t.dirty()));
    assert_eq!(fs::read_to_string(&target).unwrap(), "\u{feff}😀 new\r\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), "fix 😀\n");
    println!(
        "Verified hover, navigation, references, rename, multi-buffer edits, Quick Fix and Save All."
    );
    fs::write(&file, "\u{feff}refreshed 😀\r\n").unwrap();
    wait_for!(
        |a: &Workbench, _: &App| a.tabs[0].doc().is_some_and(|doc| !doc.dirty()
            && doc.text.as_ref() == "refreshed 😀\n"
            && doc.saved.bom
            && doc.saved.crlf)
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.activate(0, w, cx);
            app.tabs[0].doc().unwrap().editor.update(cx, |editor, cx| {
                editor.replace_all("unsaved", w, cx);
            });
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].dirty());
    fs::write(&file, "other writer").unwrap();
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().disk_warning);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.tabs[0].doc().unwrap().text.as_ref(), "unsaved");
            assert!(app.save(0, None, w, cx).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), "other writer");
            app.save(0, Some(root.join("kept.txt")), w, cx).unwrap();
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("kept.txt")).unwrap(),
        "\u{feff}unsaved"
    );
    key(cx, "cmd-k");
    key(cx, "m");
    wait_for!(|a: &Workbench, _: &App| matches!(a.picker, Some(Picker::Modes(_))));
    for ch in ["r", "u", "s", "t"] {
        key(cx, ch);
    }
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].doc().unwrap().language() == "rust");
    println!("Verified automatic reload, protected dirty edits and recovery via Save As.");
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("workbench.view.testing"), w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.testing.items.iter().any(|i| i.label == "Suite"));
    view.downgrade()
        .update_in(cx, |a, _, cx| {
            let suite = a
                .testing
                .items
                .iter()
                .find(|i| i.label == "Suite")
                .unwrap()
                .id
                .clone();
            a.test_action("toggle", Some(&suite), cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a
        .testing
        .items
        .iter()
        .any(|i| i.label == "Failing" && i.runnable));
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("testing.runAll"), w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| !a.testing.running
        && a.testing.items.iter().any(|i| i.state == "failed")
        && a.testing.items.iter().any(|i| i.state == "passed")
        && a.test_log().contains("wrong result"));
    draw(cx, "testing");
    view.downgrade()
        .update_in(cx, |a, _, cx| {
            let slow = a
                .testing
                .items
                .iter()
                .find(|i| i.label == "Cancellable")
                .unwrap()
                .id
                .clone();
            a.test_action("run", Some(&slow), cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.testing.running
        && a.testing.items.iter().any(|i| i.state == "running"));
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("testing.cancelRun"), w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| !a.testing.running && a.test_log().contains("Cancelled"));
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("explorer"), w, cx);
        })
        .unwrap();
    println!("Verified extension test discovery, run profiles, test results and cancellation.");
    exercise_saving(handle, view, root, cx).await;
    println!(
        "Verified VSIX activation, GPUI commands, document edits, save, completions, webviews, diagnostics and file search."
    );
    if std::env::var_os("CODE_GPUI_WORKBENCH_PROBE").is_some() {
        println!(
            "Verified one tour through files, extensions, webviews, debugging, tasks, notebooks, languages and tests."
        );
    }
}

async fn exercise_custom_editors(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
) {
    macro_rules! wait_for {
        ($predicate:expr) => {
            wait_until!(view, cx, $predicate)
        };
    }
    let (undo, redo, save, close) = ("cmd-z", "cmd-shift-z", "cmd-s", "cmd-w");
    let key = |cx: &mut gpui::AsyncApp, shortcut: &'static str| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(shortcut, cx), cx);
            })
            .unwrap();
    };
    let list = root.join("notes.checklist");
    let bytes = root.join("sample.bytegrid");
    fs::write(&list, "- [ ] Start\r\n").unwrap();
    fs::write(&bytes, [0, 255]).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&list, None, w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| matches!(a.tabs.first(), Some(Tab::Custom(_))));
    handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].dirty());
    key(cx, undo);
    wait_for!(|a: &Workbench, _: &App| !a.tabs[0].dirty());
    key(cx, redo);
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].dirty());
    key(cx, save);
    wait_for!(|a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    assert_eq!(fs::read_to_string(&list).unwrap(), "- [x] Start\r\n");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.choose_editor(w, cx))
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.choices.iter().any(|item| item.title == "Text Editor"));
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|a: &Workbench, _: &App| matches!(a.tabs.first(), Some(Tab::Doc(_))));
    key(cx, undo);
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].dirty());
    key(cx, redo);
    wait_for!(|a: &Workbench, _: &App| !a.tabs[0].dirty());
    key(cx, close);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&bytes, None, w, cx);
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.tabs.first().and_then(Tab::binary).is_some());
    handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].dirty());
    key(cx, undo);
    wait_for!(|a: &Workbench, _: &App| !a.tabs[0].dirty());
    key(cx, redo);
    wait_for!(|a: &Workbench, _: &App| a.tabs[0].dirty());
    key(cx, save);
    wait_for!(|a: &Workbench, _: &App| !a.tabs[0].dirty());
    assert_eq!(fs::read(&bytes).unwrap(), [1, 255]);
    key(cx, close);
    wait_for!(|a: &Workbench, _: &App| a.tabs.is_empty());
    println!(
        "Verified native checklist and hex custom editors, shared undo, redo, save, reopen and close."
    );
}

async fn exercise_hierarchies(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
) {
    let source = root.join("caller.js");
    let other = root.join("other file.txt");
    for file in [&source, &other] {
        fs::write(file, "😀 demo() {\n  demo();\n}").unwrap();
    }
    let start = Pos {
        line: 0,
        character: 3,
    };
    let end = Pos {
        line: 0,
        character: 7,
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&source, Some(start), w, cx));
        })
        .unwrap();
    // Flush deferred selection changes in the hidden test window.
    let draw = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
            })
            .unwrap();
    };
    draw(cx);
    let key = |cx: &mut gpui::AsyncApp, key| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(key, cx), cx);
            })
            .unwrap();
    };
    let command = |cx: &mut gpui::AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .selection
        .1
        == start);
    command(cx, "editor.showCallHierarchy");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.sidebar
        == Sidebar::Hierarchy
        && app.hierarchy.as_ref().is_some_and(|v| !v.page.loading
            && v.page.calls
            && !v.page.reverse));
    command(cx, "editor.showOutgoingCalls");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .hierarchy
        .as_ref()
        .is_some_and(|v| !v.page.loading && v.page.reverse));
    key(cx, "right");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .hierarchy
        .as_ref()
        .is_some_and(|v| v
            .page
            .items
            .first()
            .is_some_and(|item| item.symbol.name == "demo child child")));
    key(cx, "left");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .hierarchy
        .as_ref()
        .is_some_and(|v| !v.page.loading && !v.page.back));
    key(cx, "enter");
    draw(cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.active_path()
        == Some(other.as_path())
        && app.tabs[app.active].doc().unwrap().selection == (start, end));
    command(cx, "editor.closeCallHierarchy");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.hierarchy.is_none());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&source, Some(start), w, cx));
        })
        .unwrap();
    draw(cx);
    command(cx, "editor.showTypeHierarchy");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .hierarchy
        .as_ref()
        .is_some_and(|v| v.page.items.len() == 2 && v.page.root.is_none()));
    key(cx, "down");
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .hierarchy
        .as_ref()
        .is_some_and(|v| v
            .page
            .items
            .first()
            .is_some_and(|item| item.symbol.name == "Second parent")));
    command(cx, "editor.showSubtypes");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .hierarchy
        .as_ref()
        .is_some_and(|v| v
            .page
            .items
            .first()
            .is_some_and(|item| item.symbol.name == "Second child")));
    key(cx, "escape");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.hierarchy.is_none());
    println!(
        "Verified native call and type hierarchies, drill, back, direction switching and source navigation."
    );
}

async fn exercise_saving(
    handle: gpui::AnyWindowHandle,
    view: Entity<Workbench>,
    root: PathBuf,
    cx: &mut gpui::AsyncApp,
) {
    macro_rules! wait_for {
        ($predicate:expr) => {
            wait_until!(view, cx, $predicate)
        };
    }
    let sample = root.join("pipeline.js");
    fs::write(&sample, "source").unwrap();
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{
        "editor.formatOnSave":true,
        "editor.formatOnType":true,
        "editor.codeActionsOnSave":{"source.fixAll":"explicit"},
        "files.autoSave":"afterDelay",
        "files.autoSaveDelay":120,
    }"#,
    )
    .unwrap();
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.extension_paths = vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/save-fixture"),
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/workspace-save-fixture"),
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/hierarchy-fixture"),
            ];
            assert!(a.start_host(w, cx));
            assert!(a.open_file(&sample, None, w, cx));
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.extensions.iter().any(|e| e.id == "gpui.save-test"));
    view.downgrade()
        .update_in(cx, |a, w, cx| a.save_active(false, w, cx))
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
        .doc()
        .is_some_and(|doc| !doc.dirty() && doc.text.as_ref() == "hook formatted fix source"));
    assert_eq!(
        fs::read_to_string(&sample).unwrap(),
        "hook formatted fix source"
    );
    wait_for!(
        |a: &Workbench, _: &App| a.settings.get("files.autoSave", "javascript") == "afterDelay"
    );
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            let doc = a.tabs[a.active].doc().unwrap();
            doc.editor.update(cx, |s, cx| s.replace_all("new", w, cx));
        })
        .unwrap();
    wait_for!(|a: &Workbench, _: &App| a.tabs[a.active]
        .doc()
        .is_some_and(|doc| !doc.dirty() && doc.text.as_ref() == "hook new"));
    assert_eq!(fs::read_to_string(&sample).unwrap(), "hook new");
    let copy = root.join("workspace-copy.js");
    let draft = root.join("workspace-untitled.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.toggle_auto_save(cx);
            assert_eq!(app.settings.workspace["files.autoSave"], "off");
            app.new_file(w, cx);
            let doc = app.tabs[app.active].doc().unwrap();
            doc.editor.update(cx, |s, cx| s.replace_all("draft", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    for destination in [None, Some(copy.clone())] {
        view.update(cx, |app, _| {
            app.saves.destinations.push_back(destination);
            app.send(json!({"type":"command","id":"test.workspaceSaveAs","args":[sample]}));
        });
        wait_for!(|app: &Workbench, _: &App| app.saves.destinations.is_empty());
    }
    wait_for!(|app: &Workbench, _: &App| app.index(&copy).is_some());
    view.update(cx, |app, _| {
        assert!(app.index(&sample).is_none());
        assert!(app.tabs[app.active].path().is_none());
        assert_eq!(fs::read_to_string(&sample).unwrap(), "hook new");
        assert_eq!(fs::read_to_string(&copy).unwrap(), "hook new");
        app.saves.destinations.push_back(Some(draft.clone()));
        app.send(json!({"type":"command","id":"test.workspaceSaveAll","args":[true]}));
    });
    // Save listeners run once the new file has its name.
    wait_for!(
        |app: &Workbench, _: &App| app.index(&draft) == Some(app.active)
            && !app.tabs[app.active].dirty()
            && fs::read_to_string(&draft).is_ok_and(|text| text == "hook draft")
    );
    println!(
        "Verified extension Save As cancellation, inactive editor identity and Save All with an untitled draft."
    );
    let linked = root.join("linked.js");
    fs::write(&linked, "😀 demo() {\n  demo();\n}").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(
                &linked,
                Some(Pos {
                    line: 1,
                    character: 4
                }),
                w,
                cx
            ));
        })
        .unwrap();
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
        })
        .unwrap();
    wait_for!(
        |app: &Workbench, _: &App| app.tabs[app.active].doc().unwrap().selection.1
            == Pos {
                line: 1,
                character: 4
            }
    );
    view.read_with(cx, |app, _| app.execute("editor.action.linkedEditing"));
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc().unwrap();
        app.linked_names(&doc.editor).len() == 2
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            let name = app.linked_names(&doc.editor)[0].clone();
            doc.editor.update(cx, |state, cx| {
                state.set_selected_range(name, cx);
                state.replace("value", w, cx);
            });
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .text
        .matches("value")
        .count()
        == 2);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.active;
            let end = Pos {
                line: 2,
                character: 1,
            };
            app.set_selection(ix, end, end, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(Keystroke::parse(";").unwrap(), cx);
        })
        .unwrap();
    // linked.js has a two-space indentation step. The on-type extension
    // must see this editor's detected width, even with a four-space default.
    wait_for!(
        |app: &Workbench, _: &App| app.tabs[app.active].doc().is_some_and(|doc| doc
            .indent
            .tab_size
            == 2
            && doc.text.ends_with("\n  };"))
    );
    exercise_hierarchies(handle, &view, &root, cx).await;
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(keystroke("cmd-,", cx), cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Settings(_))
    ));
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/smoke/settings.png")
                .unwrap();
        })
        .unwrap();
    view.update(cx, |app, cx| {
        app.set_preference(true, "editor.tabSize", json!(2), cx)
    });
    assert_eq!(
        settings::Settings::load(&workspace::Project::single(root.clone()), true)
            .unwrap()
            .tab_size(None, "javascript")
            .tab_size,
        2
    );
    if std::env::var_os("CODE_GPUI_BINDINGS_PROBE").is_some() {
        let keys = settings::profile().unwrap().join("keybindings.json");
        fs::File::create_new(&keys)
            .unwrap()
            .write_all(if cfg!(windows) {
                br#"[{"key":"ctrl+k ctrl+u","command":"workbench.action.files.newUntitledFile"}]"#
            } else {
                br#"[{"key":"cmd+k cmd+u","command":"workbench.action.files.newUntitledFile"}]"#
            })
            .unwrap();
        wait_for!(|app: &Workbench, cx: &App| app
            .palette_shortcut("new", "cmd-n", cx)
            .contains(' '));
        for key in ["cmd-k", "cmd-u"] {
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_keystroke(keystroke(key, cx), cx);
                })
                .unwrap();
        }
        wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
            .doc()
            .is_some_and(|d| d.path.is_none()));
        println!("Verified live user chord loading and command dispatch.");
    }
    println!("Verified the Settings tab and a persistent workspace indentation change.");
    println!("Verified provider-linked edits and on-type formatting.");
    println!(
        "Verified manual fixes, formatting, will-save edits and delayed Auto Save through GPUI."
    );
}
