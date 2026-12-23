//! Exercise Window::prompt without showing a system sheet or requesting
//! user input. GPUI delivers the same PromptResponse as a clicked button.
use super::*;
use gpui::{EventEmitter, PromptButton, PromptResponse};

struct HiddenPrompt(FocusHandle);
impl EventEmitter<PromptResponse> for HiddenPrompt {}

impl Focusable for HiddenPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.0.clone()
    }
}

impl Render for HiddenPrompt {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
    }
}

struct Record {
    level: PromptLevel,
    text: String,
    detail: Option<String>,
    buttons: Vec<PromptButton>,
}

#[derive(Default)]
pub(in crate::workbench) struct MessageProbe(Vec<Record>);
impl gpui::Global for MessageProbe {}

pub(super) fn install(cx: &mut App) {
    install_for(cx, None);
}

pub(super) fn install_for(cx: &mut App, port: Option<u16>) {
    cx.set_global(MessageProbe::default());
    cx.set_prompt_builder(move |level, text, detail, buttons, handle, window, cx| {
        let probe = cx.global_mut::<MessageProbe>();
        let answer = match (port, probe.0.len()) {
            (Some(expected), 1) if text == "Verify Browser Connection?" => {
                assert!(detail.is_some_and(|body| {
                    body.starts_with("Test 127.0.0.1:")
                        && body.contains(&format!(" → 127.0.0.1:{expected} through"))
                        && body.contains("one HTTP HEAD / request")
                }));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Verify Once"))
                    .unwrap()
            }
            (Some(expected), n) => {
                // Only approve the listener owned by this disposable probe.
                let approve = n == 0
                    && text == format!("Forward port {expected}?")
                    && detail.is_some_and(|body| {
                        body.contains("Requested from the Ports command")
                            && body.contains(&format!("Destination 127.0.0.1:{expected}\n"))
                            && body.contains("marked to be ignored")
                    });
                buttons
                    .iter()
                    .position(|b| {
                        if approve {
                            *b == PromptButton::new("Forward Locally")
                        } else {
                            b.is_cancel()
                        }
                    })
                    .unwrap_or(usize::MAX)
            }
            (None, n)
                if std::env::var_os("CODE_GPUI_MERGE_CLI_PROBE").is_some()
                    && buttons[1].is_cancel() =>
            {
                wait_probe::answer(n, text, detail.unwrap_or_default(), buttons)
            }
            (None, n) if std::env::var_os("CODE_GPUI_MERGE_CLI_PROBE").is_some() => {
                let action = match text {
                    "Do you want to complete the merge of merge result.txt?" => {
                        "Complete with Conflicts"
                    }
                    "Save this merge result?" => "Save Result",
                    "Discard this merge draft?" => "Discard Draft",
                    _ => panic!("Unexpected CLI merge question: {text}"),
                };
                assert!(
                    detail
                        .unwrap()
                        .lines()
                        .next()
                        .unwrap()
                        .ends_with("merge result.txt")
                );
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new(action));
                usize::from(n > 1)
            }
            (None, n) if std::env::var_os("CODE_GPUI_MERGE_EDITOR_PROBE").is_some() => {
                merge_editor_probe::answer(n, text, detail.unwrap_or_default(), buttons)
            }
            (None, n) if std::env::var_os("CODE_GPUI_SAVING_PROBE").is_some() => {
                saving_probe::answer(n, text)
            }
            (None, n) if std::env::var_os("CODE_GPUI_TABS_PROBE").is_some() => {
                tabs_probe::answer(n, text)
            }
            (None, n) if std::env::var_os("CODE_GPUI_GIT_RENAME_PROBE").is_some() => {
                let detail = detail.unwrap();
                assert!(buttons[0].is_cancel());
                if n < 5 {
                    assert!(
                        detail.contains("original [A].txt")
                            && detail.contains("notes.txt")
                            && detail.contains("incoming copy.txt")
                    );
                }
                match n {
                    0 | 1 | 3 => {
                        assert_eq!(text, "Resolve both renames?");
                        assert_eq!(buttons[1], PromptButton::new("Keep Both"));
                        assert_eq!(buttons[2], PromptButton::new("Keep Current Only…"));
                        if n == 0 { 0 } else { 2 }
                    }
                    2 | 4 => {
                        assert_eq!(text, "Delete the other destination?");
                        assert!(
                            detail.contains("Permanently remove")
                                && detail.contains("incoming copy.txt from the working tree")
                        );
                        assert_eq!(buttons[1], PromptButton::new("Delete and Stage"));
                        usize::from(n == 4)
                    }
                    5 => {
                        assert_eq!(text, "Complete this file's merge?");
                        assert!(
                            detail.contains("Rename/delete conflict")
                                && detail.contains("main-left")
                                && detail.contains("Incoming    Deleted")
                        );
                        1
                    }
                    _ => panic!("Unexpected rename prompt"),
                }
            }
            (None, n) if std::env::var_os("CODE_GPUI_GIT_MERGE_DELETE_PROBE").is_some() => {
                let detail = detail.unwrap();
                let path = detail.lines().next().unwrap();
                assert!(buttons[0].is_cancel());
                match n {
                    0 | 1 => {
                        assert!(path.ends_with("notes.txt"));
                        assert_eq!(text, "Resolve this conflict by deleting the file?");
                        assert!(detail.contains("Permanently remove the working file"));
                        assert_eq!(buttons[1], PromptButton::new("Delete and Stage"));
                    }
                    2 | 3 => {
                        assert_eq!(text, "Complete this file's merge?");
                        if n == 2 {
                            assert!(
                                path.ends_with("take.txt")
                                    && detail.contains("100755 (executable)")
                            );
                        } else {
                            assert!(
                                path.ends_with("mode.sh") && detail.contains("100644 (regular")
                            );
                        }
                        assert_eq!(buttons[1], PromptButton::new("Save and Stage"));
                    }
                    _ => panic!("Unexpected merge question"),
                }
                usize::from(n != 0)
            }
            (None, n) if std::env::var_os("CODE_GPUI_GIT_MERGE_PROBE").is_some() => {
                let (question, action) = match n {
                    0 => (
                        "Do you want to complete the merge of notes.txt?",
                        "Complete with Conflicts",
                    ),
                    1 | 2 => ("Discard this merge draft?", "Discard Draft"),
                    3 | 4 => ("Complete this file's merge?", "Save and Stage"),
                    _ => panic!("Unexpected merge question"),
                };
                assert_eq!(text, question);
                assert!(
                    detail
                        .unwrap()
                        .lines()
                        .next()
                        .unwrap()
                        .ends_with("notes.txt")
                );
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new(action));
                usize::from(n > 0 && n % 2 == 0)
            }
            (None, n) if std::env::var_os("CODE_GPUI_OFFLINE_ROLLBACK_PROBE").is_some() => {
                let (expected, action) = match n {
                    0 | 1 => (
                        "Downgrade code-gpui.workbench-extension from 0.3.0 to 0.2.0 offline?",
                        "Downgrade for Workspace",
                    ),
                    2 => (
                        "Update code-gpui.workbench-extension from 0.2.0 to 0.3.0 offline?",
                        "Update for Workspace",
                    ),
                    _ => panic!("Unexpected offline prompt {text}"),
                };
                assert_eq!(text, expected);
                let message = detail.unwrap();
                assert!(message.contains("Local VSIX · No verified signature"));
                assert!(message.contains("Verified SHA-256: "));
                assert!(message.contains("No required dependencies."));
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new(action));
                usize::from(n > 0)
            }
            (None, n) if std::env::var_os("CODE_GPUI_EXTENSION_PROFILES_PROBE").is_some() => {
                assert!(buttons[0].is_cancel());
                let expected = match n {
                    0 | 1 | 4 | 6 => {
                        assert_eq!(text, "Use extension profile “Review”?");
                        let message = detail.unwrap();
                        assert!(
                            message.contains("local.profile-test 1.0.0")
                                && message.contains("SHA-256 ")
                                && message.contains("run code as your user")
                        );
                        if n == 4 {
                            assert!(message.contains("· Disabled"));
                        }
                        "Approve and Switch"
                    }
                    2 => {
                        assert_eq!(
                            text,
                            "Disable local.profile-test for extension profile “Review”?"
                        );
                        "Disable"
                    }
                    3 | 7 => {
                        assert_eq!(text, "Use extension profile “Workspace Only”?");
                        "Approve and Switch"
                    }
                    5 => {
                        assert_eq!(
                            text,
                            "Enable local.profile-test for extension profile “Review”?"
                        );
                        "Enable"
                    }
                    _ => panic!("Unexpected profile prompt {text}"),
                };
                assert_eq!(buttons[1], PromptButton::new(expected));
                usize::from(n > 0)
            }
            (None, n) if std::env::var_os("CODE_GPUI_BULK_UPDATES_PROBE").is_some() => {
                let info = detail.unwrap();
                let action = match n {
                    0 | 1 | 2 | 5 => {
                        assert_eq!(text, "Check for extension updates?");
                        assert!(
                            info.contains("code-gpui.workbench-extension")
                                && info.contains("local.helper · Disabled")
                        );
                        "Check and Download for Review"
                    }
                    3 | 6 => {
                        assert_eq!(text, "Download required extensions from Open VSX?");
                        assert!(info.ends_with("\n\nlocal.shared"));
                        "Download for Review"
                    }
                    4 | 7 => {
                        assert_eq!(text, "Update 2 workspace extensions?");
                        assert!(info.contains("code-gpui.workbench-extension 0.1.0 → 0.2.0"));
                        assert!(info.contains("local.helper 1.0.0 → 2.0.0"));
                        assert!(info.contains("local.shared 1.0.0"));
                        assert_eq!(info.matches("Unsigned package.").count(), 3);
                        "Update All for Workspace"
                    }
                    _ => panic!("Unexpected update prompt {text}"),
                };
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new(action));
                usize::from(!matches!(n, 0 | 4))
            }
            (None, n) if std::env::var_os("CODE_GPUI_EXTENSION_VERSIONS_PROBE").is_some() => {
                assert_eq!(
                    text,
                    "Downgrade code-gpui.workbench-extension from 0.1.0 to 0.0.8?"
                );
                assert!(detail.is_some_and(
                    |s| s.contains("Open VSX (universal)") && s.contains("Unsigned package.")
                ));
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new("Downgrade for Workspace"));
                assert!(n < 2);
                n
            }
            (None, n) if std::env::var_os("CODE_GPUI_GIT_PARTIAL_PROBE").is_some() => {
                assert_eq!(
                    text,
                    [
                        "Revert selected line?",
                        "Revert selected line?",
                        "Revert current hunk?"
                    ][n]
                );
                let body = detail.unwrap();
                assert!(body.lines().next().unwrap().ends_with("notes.txt"));
                assert!(body.contains("Staged changes will be kept."));
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new("Revert"));
                usize::from(n != 0)
            }
            (None, n) if std::env::var_os("CODE_GPUI_GIT_ACTIONS_PROBE").is_some() => {
                let label = ["Fetch", "Fetch", "Pull", "Push", "Stash", "Apply Stash"][n];
                assert_eq!(text, format!("Git: {label}?"));
                let body = detail.unwrap();
                assert!(body.lines().next().unwrap().ends_with("first"));
                assert!(body.contains("Branch  main"));
                if n < 4 {
                    assert!(
                        body.lines().any(
                            |line| line.starts_with("Endpoint  ") && line.ends_with("bare.git")
                        )
                    );
                }
                assert!(buttons[0].is_cancel());
                assert_eq!(buttons[1], PromptButton::new(label));
                usize::from(n != 0)
            }
            (None, n) if std::env::var_os("CODE_GPUI_PROXY_AUTH_PROBE").is_some() => {
                assert!(detail.is_some_and(|body| body.starts_with(
                    "Proxy https://relay.invalid:8443\nConnection to https://service.invalid\n"
                )));
                let label = match n {
                    0 if text == "Sign in to this proxy?" => "Enter Credentials",
                    1 if text == "Send these proxy credentials once?" => "Send Once",
                    _ => panic!("unexpected offline proxy approval"),
                };
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new(label))
                    .unwrap()
            }
            (None, 0) if text == "Check this managed connection?" => {
                assert!(detail.is_some_and(|d| {
                    d.starts_with("Resolver local.managed\nTarget sample+test\n")
                }));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Check Once"))
                    .unwrap()
            }
            (_, 0)
                if text == "Start this MCP server once?"
                    && std::env::var_os("CODE_GPUI_MCP_PROBE").is_some() =>
            {
                let body = detail.expect("MCP approval must include the actual invocation");
                let server = workspace::canonicalize(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("host/test/mcp-fixture/server.cjs"),
                )
                .unwrap();
                let arguments = serde_json::json!([server, "normal"]);
                assert!(body.starts_with("Extension local.mcp\nServer Fixture MCP\n"));
                assert!(body.contains(&format!("\nArguments {arguments}\n")));
                assert!(body.contains("GPUI_SAMPLE") && !body.contains("example-hidden"));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Start Once"))
                    .unwrap()
            }
            (None, n)
                if std::env::var_os("CODE_GPUI_DEVICE_PROBE").is_some()
                    || std::env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some() =>
            {
                let (title, expected, label) =
                    if std::env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some() {
                        [
                            (
                                "Start this MCP server once?",
                                "Extension local.device",
                                "Start Once",
                            ),
                            (
                                "Review device sign-in?",
                                "https://tools.invalid/metadata",
                                "Review",
                            ),
                            (
                                "Choose device sign-in",
                                "https://login.invalid",
                                "Enterprise Device Sign-In",
                            ),
                            (
                                "Check enterprise sign-in settings?",
                                "https://id.invalid/tenant",
                                "Check Providers",
                            ),
                            ("Start enterprise device sign-in?", "tools.read", "Sign In"),
                            (
                                "Sign in on the provider’s site",
                                "EXAMPLE",
                                "I Entered the Code",
                            ),
                            (
                                "Request access for this resource?",
                                "https://tools.invalid/mcp",
                                "Request Assertion",
                            ),
                            (
                                "Approve this resource client?",
                                "tool-client",
                                "Use Public Client",
                            ),
                            (
                                "Share account access with this MCP server?",
                                "tools.read",
                                "Allow Once",
                            ),
                        ][n]
                    } else {
                        [
                            (
                                "Start this MCP server once?",
                                "Extension local.device",
                                "Start Once",
                            ),
                            (
                                "Review device sign-in?",
                                "https://tools.invalid/metadata",
                                "Review",
                            ),
                            (
                                "Check this sign-in provider?",
                                "https://id.invalid/tenant",
                                "Check Provider",
                            ),
                            (
                                "Choose a public device client",
                                "https://id.invalid/register",
                                "Register Public Client",
                            ),
                            (
                                "Sign in on the provider’s site",
                                "SAMPLE-123",
                                "I Entered the Code",
                            ),
                            (
                                "Share account access with this MCP server?",
                                "Scopes tools.read",
                                "Allow Once",
                            ),
                        ][n]
                    };
                assert_eq!(text, title);
                assert!(detail.is_some_and(|d| d.contains(expected) && !d.contains("private-")));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new(label))
                    .unwrap()
            }
            _ if text.ends_with(" with local.speech?") => {
                assert!(detail.is_some_and(|body| body.contains("Provider local.speech (sample)")));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Allow Once"))
                    .unwrap()
            }
            _ if text == "Insert dictated text?" => {
                assert_eq!(detail, Some("voice sample 🌈"));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Replace Selection"))
                    .unwrap()
            }
            (_, 0) if text == "Share this search with the extension?" => {
                assert!(detail.is_some_and(|body| body.contains("Provider test.recommendations")));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Allow Once"))
                    .unwrap()
            }
            (_, 0) if text == "Share this search with local.semantic?" => {
                let body = detail.expect("search approval must include the query and folder");
                assert!(body.contains("Query find") && body.contains("hello-world"));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Allow Once"))
                    .unwrap()
            }
            (None, 0 | 1)
                if text == "Do you want to restore the contents of 'history-renamed.txt'?"
                    && std::env::var_os("CODE_GPUI_HISTORY_PROBE").is_some() =>
            {
                assert_eq!(detail, Some("Restoring will discard any unsaved changes."));
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Restore"))
                    .unwrap()
            }
            (None, 2)
                if text == "Do you want to delete all entries of all files in local history?"
                    && std::env::var_os("CODE_GPUI_HISTORY_PROBE").is_some() =>
            {
                buttons
                    .iter()
                    .position(|b| *b == PromptButton::new("Delete All"))
                    .unwrap()
            }
            // Approve the export, the provider read and the import in turn.
            (None, 0..3) if std::env::var_os("CODE_GPUI_PROFILE_PROBE").is_some() => {
                buttons.iter().position(|b| !b.is_cancel()).unwrap()
            }
            (_, 0) => 0, // synthetic OK
            (_, 1) => 1, // second of two identically named actions
            (_, 3) if text == "Allow gpui.native-ui-test to use this language model?" => 1,
            (_, 4) if text == "Run the test tool?" => 0,
            _ => buttons
                .iter()
                .position(PromptButton::is_cancel)
                .unwrap_or(0),
        };
        probe.0.push(Record {
            level,
            text: text.into(),
            detail: detail.map(str::to_string),
            buttons: buttons.to_vec(),
        });
        let view = cx.new(|cx| HiddenPrompt(cx.focus_handle()));
        let prompt = handle.with_view(view.clone(), window, cx);
        cx.defer(move |cx| view.update(cx, |_, cx| cx.emit(PromptResponse(answer))));
        prompt
    });
}

pub(super) fn prompt_count(cx: &App) -> usize {
    cx.global::<MessageProbe>().0.len()
}

pub(super) fn compared(cx: &App) -> bool {
    let prompts = &cx.global::<MessageProbe>().0;
    matches!(prompts.as_slice(), [prompt] if prompt.text == "Compare edit session identities?"
        && prompt.buttons[0] == PromptButton::new("Compare"))
}

pub(super) fn verify_profile(cx: &App) {
    let prompts = &cx.global::<MessageProbe>().0;
    let reviews = [
        (
            "Export",
            "test.profiles / count = 3\n\
             Shortcut ctrl+k ctrl+g = workbench.action.toggleSidebarVisibility",
        ),
        (
            "Read Profile",
            "The extension will receive this reference and may contact its provider.\nshortcuts",
        ),
        (
            "Import",
            "Shortcut ctrl+k ctrl+g = editor.action.toggleWordWrap when editorTextFocus. \
             Overlaps View: Toggle Primary Side Bar Visibility (ctrl+k ctrl+g)",
        ),
    ];
    assert_eq!(prompts.len(), reviews.len());
    for (prompt, (action, detail)) in prompts.iter().zip(reviews) {
        assert_eq!(prompt.level, PromptLevel::Warning);
        assert!(prompt.text.contains("test.profiles (fixture)"));
        assert_eq!(prompt.detail.as_deref().unwrap().trim(), detail);
        assert_eq!(
            prompt.buttons,
            [PromptButton::new(action), PromptButton::cancel("Cancel")]
        );
    }
}

pub(super) fn verify(cx: &App) {
    let prompts = &cx.global::<MessageProbe>().0;
    assert_eq!(prompts.len(), 5);
    assert_eq!(prompts[3].level, PromptLevel::Warning);
    assert!(
        prompts[3]
            .detail
            .as_ref()
            .unwrap()
            .contains("gpui.guarded-model-test")
    );
    assert_eq!(
        prompts[3].buttons,
        [
            PromptButton::new("Deny for Session"),
            PromptButton::new("Allow for Session"),
            PromptButton::cancel("Cancel"),
        ]
    );
    assert_eq!(prompts[4].level, PromptLevel::Warning);
    assert!(
        prompts[4]
            .detail
            .as_ref()
            .unwrap()
            .contains("gpui.native-ui-test")
    );
    assert_eq!(
        prompts[4].buttons,
        [
            PromptButton::new("Allow Once"),
            PromptButton::cancel("Cancel")
        ]
    );
    assert_eq!(prompts[0].level, PromptLevel::Info);
    assert_eq!(prompts[0].text, "Sync complete");
    assert_eq!(prompts[0].buttons, [PromptButton::ok("OK")]);
    assert_eq!(prompts[1].level, PromptLevel::Warning);
    assert_eq!(
        prompts[1].detail.as_deref(),
        Some("Two copies remain.\nChoose one.")
    );
    let label = if cfg!(windows) {
        "&Save && exit"
    } else {
        "Save & exit"
    };
    assert_eq!(
        prompts[1].buttons,
        [
            PromptButton::new(label),
            PromptButton::new(label),
            PromptButton::cancel("Stay")
        ]
    );
    assert_eq!(prompts[2].level, PromptLevel::Critical);
    assert_eq!(
        prompts[2].buttons,
        [PromptButton::new("Retry"), PromptButton::cancel("Ignore")]
    );
}
