//! The small extensions that come with VS Code. The extension host runs them
//! as they are, and each one loads when something needs it.
use super::*;
use crate::shell_env;
use gpui::FutureExt as _;

/// They can wait until a new window is ready to work with.
const DELAY: Duration = Duration::from_secs(3);

/// The workflows that run with some of these extensions. Others have only
/// the providers that they bring along.
#[cfg(feature = "smoke")]
const PROBES: &[(&str, &str)] = &[
    (
        "CODE_GPUI_CONFIGURATION_FILES_PROBE",
        "configuration-editing",
    ),
    ("CODE_GPUI_CONFLICT_ACTIONS_PROBE", "merge-conflict"),
    ("CODE_GPUI_DIAGRAMS_PROBE", "mermaid-markdown-features"),
    (
        "CODE_GPUI_EXTENSION_EDITING_PROBE",
        "extension-editing,git-base",
    ),
    ("CODE_GPUI_EXTENSION_DEBUG_PROBE", "javascript-debug"),
    ("CODE_GPUI_EXTENSION_TESTS", "*"),
    ("CODE_GPUI_EXTENSION_MENUS_PROBE", "merge-conflict"),
    ("CODE_GPUI_FORMULAS_PROBE", "markdown-math"),
    ("CODE_GPUI_GIT_API_PROBE", "git-base"),
    ("CODE_GPUI_GIT_ASKING_PROBE", "git-base"),
    ("CODE_GPUI_GIT_CARDS_PROBE", "git-base"),
    ("CODE_GPUI_JS_DEBUG_PROBE", "javascript-debug"),
    (
        "CODE_GPUI_JS_PROFILE_PROBE",
        "javascript-debug,javascript-profiles",
    ),
    ("CODE_GPUI_PAGE_DEBUG_PROBE", "javascript-debug"),
    ("CODE_GPUI_LAUNCHER_PROBE", "configuration-editing"),
    (
        "CODE_GPUI_MARKDOWN_EDITOR_PROBE",
        "mermaid-markdown-features",
    ),
    ("CODE_GPUI_NPM_SCRIPTS_PROBE", "npm"),
    ("CODE_GPUI_PHP_PROBE", "php-language-features"),
    ("CODE_GPUI_REFERENCES_VIEW_PROBE", "references-view"),
    ("CODE_GPUI_SCREEN_READER_PROBE", "terminal-suggest"),
    ("CODE_GPUI_SEARCH_TEXT_PROBE", "search-result"),
    ("CODE_GPUI_SEARCH_TEXT_LARGE_PROBE", "search-result"),
    ("CODE_GPUI_TERMINAL_SUGGEST_PROBE", "terminal-suggest"),
    ("CODE_GPUI_TERMINAL_TOLD_PROBE", "terminal-suggest"),
    ("CODE_GPUI_TYPESCRIPT_PROJECTS_PROBE", "references-view"),
];

/// All of them outside of workflows.
fn names() -> &'static str {
    #[cfg(feature = "smoke")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--smoke-test")
    {
        let mut probes = PROBES.iter();
        let found = probes.find(|(probe, _)| std::env::var_os(probe).is_some());
        return found.map_or("", |(_, names)| names);
    }
    "*"
}

impl Workbench {
    /// The extensions that the next extension host brings along.
    pub(super) fn bundled_extensions(&self) -> &'static str {
        if !self.disable_extensions {
            names()
        } else {
            ""
        }
    }

    /// Start the extension host for them when nothing else did.
    pub(super) fn start_host_soon(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.host.is_some() || self.bundled_extensions().is_empty() {
            return;
        }
        cx.spawn_in(w, async move |owner, cx| {
            cx.background_executor().timer(DELAY).await;
            let _ = owner.update_here(cx, |app, w, cx| {
                if app.host.is_none() && !app.bundled_extensions().is_empty() {
                    app.start_first_host(w, cx);
                }
            });
        })
        .detach();
    }

    /// Extensions need what the shell sets, so wait for its answer.
    pub(super) fn start_first_host(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(answer) = shell_env::waiting() else {
            self.start_host(w, cx);
            return;
        };
        let limit = &self
            .settings
            .get("application.shellEnvironmentResolutionTimeout", "");
        let limit = Duration::from_secs_f64(limit.as_f64().unwrap_or(10.).clamp(1., 120.));
        let executor = cx.background_executor().clone();
        cx.spawn_in(w, async move |owner, cx| {
            let _ = answer.recv().with_timeout(limit, &executor).await;
            let _ = owner.update_here(cx, |app, w, cx| {
                if app.host.is_some() {
                    return;
                }
                if let Some(problem) = shell_env::problem() {
                    app.message("warn", problem, cx);
                }
                app.start_host(w, cx);
            });
        })
        .detach();
    }

    /// Whether an extension can be turned off, but not removed.
    pub(super) fn is_bundled(&self, id: &str) -> bool {
        // Git belongs to the editor itself. It has a setting.
        self.is_builtin(id) && !self.is_installed(id) && !id.eq_ignore_ascii_case("vscode.git")
    }
}
