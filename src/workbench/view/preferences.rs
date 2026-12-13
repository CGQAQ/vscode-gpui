use super::*;

struct Setting {
    key: &'static str,
    title: &'static str,
    help: &'static str,
    values: &'static [&'static str],
}

// The first entry is the built-in default.
const SETTINGS: &[Setting] = &[
    Setting {
        key: "files.autoSave",
        title: "Files · Auto Save",
        help: "Save existing text files on a timer or when focus changes.",
        values: &["off", "afterDelay", "onFocusChange", "onWindowChange"],
    },
    Setting {
        key: "files.autoSaveDelay",
        title: "Files · Auto Save Delay",
        help: "Milliseconds of inactivity before a delayed save.",
        values: &["1000", "500", "2000", "5000"],
    },
    Setting {
        key: "files.exclude",
        title: "Files · Exclude",
        help: "Hide paths in Explorer and search. Use workspace-relative glob patterns and prefix exceptions with !.",
        values: &[],
    },
    Setting {
        key: "search.exclude",
        title: "Search · Exclude",
        help: "Add search-only exclusions or set an inherited pattern to false to include it.",
        values: &[],
    },
    Setting {
        key: "explorer.excludeGitIgnore",
        title: "Explorer · Exclude Git Ignore",
        help: "Hide files and folders matching .gitignore rules in Explorer.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.useIgnoreFiles",
        title: "Search · Use Ignore Files",
        help: "Apply .gitignore, .ignore and .rgignore rules in search and Quick Open.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.useParentIgnoreFiles",
        title: "Search · Use Parent Ignore Files",
        help: "Use ignore files in parent directories when Use Ignore Files is enabled.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.useGlobalIgnoreFiles",
        title: "Search · Use Global Ignore Files",
        help: "Apply global Git ignore rules when Use Ignore Files is enabled.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.encoding",
        title: "Files · Encoding",
        help: "Default encoding for new local text files and files without a Unicode byte order mark.",
        values: document::TextEncoding::IDS,
    },
    Setting {
        key: "files.eol",
        title: "Files · End of Line",
        help: "Default line ending for new files and files without a line break.",
        values: &["auto", "\n", "\r\n"],
    },
    Setting {
        key: "workbench.editor.focusRecentEditorAfterClose",
        title: "Workbench · Focus Recent Editor After Close",
        help: "Return to the most recently used editor in the group. Turn off to select the adjacent tab.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.closeEmptyGroups",
        title: "Workbench · Close Empty Groups",
        help: "Close an editor group when its last editor is closed or moved.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.openSideBySideDirection",
        title: "Workbench · Open Side By Side Direction",
        help: "Choose where to open editors beside the active group.",
        values: &["right", "down"],
    },
    Setting {
        key: "workbench.editor.openPositioning",
        title: "Workbench · Open Positioning",
        help: "Open new tabs beside the active editor or at either end of the group.",
        values: &["right", "left", "first", "last"],
    },
    Setting {
        key: "workbench.editor.enablePreview",
        title: "Workbench · Enable Preview",
        help: "Reuse a preview tab when you single-click a file in Explorer or Search.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.enablePreviewFromQuickOpen",
        title: "Workbench · Preview From Quick Open",
        help: "Open Quick Open results in a preview tab when previews are enabled.",
        values: &["false", "true"],
    },
    Setting {
        key: "zenMode.fullScreen",
        title: "Zen Mode · Full Screen",
        help: "Enter full screen with Zen Mode and leave it on exit if Zen Mode started it.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.centerLayout",
        title: "Zen Mode · Center Layout",
        help: "Center the editor area in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.hideActivityBar",
        title: "Zen Mode · Hide Activity Bar",
        help: "Hide the activity bar while in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.hideStatusBar",
        title: "Zen Mode · Hide Status Bar",
        help: "Hide the status bar while in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.hideLineNumbers",
        title: "Zen Mode · Hide Line Numbers",
        help: "Hide line numbers without changing the file’s editor options.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.showTabs",
        title: "Zen Mode · Show Tabs",
        help: "Show all tabs, one active tab per group, or no tabs in Zen Mode.",
        values: &["multiple", "single", "none"],
    },
    Setting {
        key: "zenMode.silentNotifications",
        title: "Zen Mode · Silent Notifications",
        help: "Only show errors and prompts while in Zen Mode. Other messages remain in Output.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.restore",
        title: "Zen Mode · Restore",
        help: "Return to Zen Mode when reopening a workspace closed in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.centeredLayoutAutoResize",
        title: "Workbench · Centered Layout Auto Resize",
        help: "Use the full editor area for side-by-side groups and diff editors.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.centeredLayoutFixedWidth",
        title: "Workbench · Centered Layout Fixed Width",
        help: "Keep the editor width when resizing the window in Centered Layout.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.stickyScroll.enabled",
        title: "Editor · Sticky Scroll",
        help: "Keep enclosing source lines visible while scrolling.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.stickyScroll.maxLineCount",
        title: "Editor · Sticky Scroll · Maximum Lines",
        help: "Limit the number of pinned lines. Use settings.json for any value from 1 to 20.",
        values: &["5", "1", "2", "3", "4", "6", "8", "10", "20"],
    },
    Setting {
        key: "editor.stickyScroll.defaultModel",
        title: "Editor · Sticky Scroll · Source",
        help: "Choose document symbols, folding ranges or indentation for the enclosing lines.",
        values: &["outlineModel", "foldingProviderModel", "indentationModel"],
    },
    Setting {
        key: "editor.stickyScroll.scrollWithEditor",
        title: "Editor · Sticky Scroll · Scroll With Editor",
        help: "Move pinned text with the horizontal scrollbar.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.guides.indentation",
        title: "Editor · Guides · Indentation",
        help: "Draw a vertical guide at each indentation level.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.guides.highlightActiveIndentation",
        title: "Editor · Guides · Highlight Active Indentation",
        help: "Highlight the indentation guide for the block at the cursor.",
        values: &["true", "false", "always"],
    },
    Setting {
        key: "editor.minimap.enabled",
        title: "Editor · Minimap",
        help: "Show a miniature view of the document next to the editor.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.side",
        title: "Editor · Minimap Side",
        help: "Choose which side of the editor contains the minimap.",
        values: &["right", "left"],
    },
    Setting {
        key: "editor.minimap.size",
        title: "Editor · Minimap Size",
        help: "Scroll with the document, shrink long files to fit, or fill the available height.",
        values: &["proportional", "fit", "fill"],
    },
    Setting {
        key: "editor.minimap.showSlider",
        title: "Editor · Minimap Slider",
        help: "Show the draggable viewport when hovering or keep it visible.",
        values: &["mouseover", "always"],
    },
    Setting {
        key: "editor.minimap.renderCharacters",
        title: "Editor · Minimap Characters",
        help: "Draw miniature characters. Turn off to draw solid blocks.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.scale",
        title: "Editor · Minimap Scale",
        help: "Set the size of characters in the minimap.",
        values: &["1", "2", "3"],
    },
    Setting {
        key: "editor.minimap.maxColumn",
        title: "Editor · Minimap Max Column",
        help: "Limit the number of columns shown. Narrow panes use fewer columns.",
        values: &["120", "60", "80", "100", "160", "200"],
    },
    Setting {
        key: "editor.renderWhitespace",
        title: "Editor · Render Whitespace",
        help: "Show spaces as dots and tabs as arrows. Boundary hides single spaces between words.",
        values: &["selection", "none", "boundary", "trailing", "all"],
    },
    Setting {
        key: "editor.rulers",
        title: "Editor · Rulers",
        help: "Draw vertical lines at these columns. Use settings.json for custom columns and colors.",
        values: &["[]", "[80]", "[100]", "[120]", "[80,120]"],
    },
    Setting {
        key: "editor.fontSize",
        title: "Editor · Font Size",
        help: "Text size in pixels before applying editor zoom.",
        values: &["13", "12", "14", "16", "18", "20", "24"],
    },
    Setting {
        key: "editor.lineHeight",
        title: "Editor · Line Height",
        help: "Use 0 for automatic spacing, a multiplier below 8, or a height in pixels.",
        values: &["0", "1.25", "1.5", "18", "20", "24", "28", "32"],
    },
    Setting {
        key: "editor.lineNumbers",
        title: "Editor · Line Numbers",
        help: "Show absolute numbers, distance from the cursor, every tenth line, or hide the numbers.",
        values: &["on", "relative", "interval", "off"],
    },
    Setting {
        key: "editor.comments.insertSpace",
        title: "Editor · Comments · Insert Space",
        help: "Add a space between the comment marker and the text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.comments.ignoreEmptyLines",
        title: "Editor · Comments · Ignore Empty Lines",
        help: "Skip blank lines when adding line comments to a selection.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.detectIndentation",
        title: "Editor · Detect Indentation",
        help: "Infer tabs or spaces and their width from a file when opening it.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.tabSize",
        title: "Editor · Tab Size",
        help: "Number of spaces in one indentation level.",
        values: &["4", "2", "8"],
    },
    Setting {
        key: "editor.insertSpaces",
        title: "Editor · Insert Spaces",
        help: "Use spaces for indentation when pressing Tab.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.formatOnSave",
        title: "Editor · Format On Save",
        help: "Use the language formatter before saving a document.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.formatOnType",
        title: "Editor · Format On Type",
        help: "Format when you type a character requested by your formatter.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.inlineSuggest.enabled",
        title: "Editor · Inline Suggestions",
        help: "Show suggestions from language extensions as you type.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlineSuggest.showToolbar",
        title: "Editor · Inline Suggestion Toolbar",
        help: "Choose when the inline suggestion controls appear.",
        values: &["onHover", "always", "never"],
    },
    Setting {
        key: "editor.suggest.insertMode",
        title: "Editor · Suggest Insert Mode",
        help: "Keep or replace a word’s suffix when accepting a completion.",
        values: &["insert", "replace"],
    },
    Setting {
        key: "editor.links",
        title: "Editor · Links",
        help: "Underline links and open them with Ctrl+click or Cmd+click.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.codeLens",
        title: "Editor · CodeLens",
        help: "Show extension actions above the code they apply to.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlayHints.enabled",
        title: "Editor · Inlay Hints",
        help: "Show type and parameter hints alongside your code.",
        values: &["on", "off"],
    },
    Setting {
        key: "debug.openDebug",
        title: "Debug · Open Debug",
        help: "Choose when the Run and Debug view opens automatically.",
        values: &[
            "openOnDebugBreak",
            "openOnSessionStart",
            "openOnFirstSessionStart",
            "neverOpen",
        ],
    },
    Setting {
        key: "debug.toolBarLocation",
        title: "Debug · Tool Bar Location",
        help: "Float the controls above the editor, dock them in Run and Debug, put them in the title bar or hide them.",
        values: &["floating", "docked", "commandCenter", "hidden"],
    },
    Setting {
        key: "debug.showInStatusBar",
        title: "Debug · Show in Status Bar",
        help: "Choose when the debug configuration picker appears in the status bar.",
        values: &["onFirstSessionStart", "always", "never"],
    },
    Setting {
        key: "debug.enableStatusBarColor",
        title: "Debug · Enable Status Bar Color",
        help: "Use the theme’s debugging colors during a debug session.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.internalConsoleOptions",
        title: "Debug · Internal Console Options",
        help: "Choose when to open the Debug Console. A launch configuration can override this setting.",
        values: &["openOnFirstSessionStart", "openOnSessionStart", "neverOpen"],
    },
    Setting {
        key: "debug.console.closeOnEnd",
        title: "Debug · Console · Close on End",
        help: "Hide the Debug Console when the last session ends. Its output remains available.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.inlineValues",
        title: "Debug · Inline Values",
        help: "Show values beside source lines while paused. Auto uses language providers. On also matches local variable names.",
        values: &["auto", "on", "off"],
    },
    Setting {
        key: "git.blame.statusBarItem.enabled",
        title: "Git · Blame in Status Bar",
        help: "Show who last changed the current line. Click the author to open the commit diff.",
        values: &["true", "false"],
    },
    Setting {
        key: "git.blame.editorDecoration.enabled",
        title: "Git · Blame in Editor",
        help: "Show the commit subject, author and age at the end of the current line.",
        values: &["false", "true"],
    },
    Setting {
        key: "git.blame.ignoreWhitespace",
        title: "Git · Ignore Whitespace in Blame",
        help: "Look through whitespace-only changes when identifying a line’s author.",
        values: &["false", "true"],
    },
    Setting {
        key: "scm.diffDecorations",
        title: "Source Control · Diff Decorations",
        help: "Show line changes in the editor gutter, the overview ruler, or both.",
        values: &["all", "gutter", "overview", "none"],
    },
    Setting {
        key: "editor.colorDecorators",
        title: "Editor · Color Decorators",
        help: "Preview color literals in the text editor.",
        values: &["true", "false"],
    },
];

impl Workbench {
    pub(super) fn preferences_view(&self, page: &settings::Page, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let workspace = page.workspace;
        let query = page.filter.read(cx).value().to_lowercase();
        let mut controls = row()
            .gap(px(18.))
            .border_b_1()
            .border_color(rgb(colors.border));
        for (name, scope) in [("User", false), ("Workspace", true)] {
            controls = controls.child(
                row()
                    .id(name)
                    .h(px(36.))
                    .cursor_pointer()
                    .when(workspace == scope, |s| {
                        s.border_b_2()
                            .border_color(rgb(colors.accent))
                            .text_color(rgb(colors.bright))
                    })
                    .child(name)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(Tab::Settings(page)) = app.tabs.get_mut(app.active) {
                            page.workspace = scope;
                            cx.notify();
                        }
                    })),
            );
        }
        controls = controls.child(spacer()).child(
            div()
                .id("open-settings-json")
                .text_color(rgb(colors.link))
                .cursor_pointer()
                .hover(|s| s.underline())
                .child("Open JSON")
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.open_preference_file(
                        if workspace {
                            "settings.workspace"
                        } else {
                            "settings.user"
                        },
                        w,
                        cx,
                    );
                })),
        );
        let mut list = col()
            .id("settings-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let mut count = 0;
        for item in SETTINGS {
            let key = item.key;
            let label = format!("{} {} {}", item.title, key, item.help).to_lowercase();
            if !query.split_whitespace().all(|term| label.contains(term)) {
                continue;
            }
            count += 1;
            let value = if workspace {
                self.settings.workspace.get(key)
            } else {
                None
            }
            .or_else(|| self.settings.user.get(key));
            let current = value
                .filter(|_| !item.values.is_empty())
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .unwrap_or_else(|| item.values.first().copied().unwrap_or_default().into());
            let mut options = row().gap(px(4.)).flex_wrap();
            if item.values.is_empty() {
                options = options.child(
                    row()
                        .id(key)
                        .cursor_pointer()
                        .text_color(rgb(colors.link))
                        .hover(|s| s.underline())
                        .child("Edit in settings JSON")
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.open_preference_file(
                                if workspace {
                                    "settings.workspace"
                                } else {
                                    "settings.user"
                                },
                                w,
                                cx,
                            );
                        })),
                );
            } else if key == "files.encoding" {
                let id = current.clone();
                let label = document::TextEncoding::parse(&id)
                    .unwrap_or_default()
                    .label();
                options = options.child(
                    row()
                        .id("settings-encoding")
                        .px(px(10.))
                        .h(px(25.))
                        .rounded(px(2.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .bg(rgb(colors.input))
                        .hover(|s| s.bg(rgb(colors.hover)))
                        .child(format!("{label}  ▾"))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.pick(
                                Picker::Encoding(encoding::Menu::setting(workspace, &id)),
                                w,
                                cx,
                            );
                        })),
                );
            } else {
                for (i, &choice) in item.values.iter().enumerate() {
                    let active = current == choice;
                    let title = match choice {
                        "\n" => "LF",
                        "\r\n" => "CRLF",
                        "auto" if key == "files.eol" => "Auto",
                        "true" => "On",
                        "false" => "Off",
                        "[]" => "Off",
                        "[80]" => "80",
                        "[100]" => "100",
                        "[120]" => "120",
                        "[80,120]" => "80 and 120",
                        "afterDelay" => "After Delay",
                        "onFocusChange" => "On Focus Change",
                        "onWindowChange" => "On Window Change",
                        "onHover" => "On Hover",
                        _ => choice,
                    };
                    options = options.child(
                        row()
                            .id((key, i))
                            .px(px(10.))
                            .h(px(25.))
                            .rounded(px(2.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .bg(rgb(if active { colors.button } else { colors.input }))
                            .text_color(rgb(if active {
                                colors.button_text
                            } else {
                                colors.text
                            }))
                            .hover(|s| {
                                s.bg(rgb(if active {
                                    colors.button_hover
                                } else {
                                    colors.hover
                                }))
                            })
                            .child(title)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let value =
                                    serde_json::from_str(choice).unwrap_or_else(|_| json!(choice));
                                app.set_preference(workspace, key, value, cx);
                            })),
                    );
                }
            }
            if !item.values.is_empty() && !item.values.contains(&current.as_str()) {
                options = options.child(
                    div()
                        .text_color(rgb(colors.dim))
                        .child(format!("Custom · {current}")),
                );
            }
            let overridden = !workspace && self.settings.workspace.get(key).is_some();
            list = list.child(
                col()
                    .flex_shrink_0()
                    .py(px(13.))
                    .gap(px(6.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(colors.bright))
                            .child(item.title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(item.help),
                    )
                    .child(options)
                    .when(overridden, |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(colors.link))
                                .child("Overridden in Workspace"),
                        )
                    }),
            );
        }
        if count == 0 {
            list = list.child(
                div()
                    .mt(px(22.))
                    .child("No matching settings. Open JSON for other preferences."),
            );
        }
        col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(26.))
            .pt(px(22.))
            .gap(px(9.))
            .text_size(px(13.))
            .child(Input::new(&page.filter).cleanable(true))
            .child(controls)
            .child(list)
    }
}
