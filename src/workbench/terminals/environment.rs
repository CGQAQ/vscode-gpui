//! Variables that extensions add to the shells of the window. A shell gets
//! them when it starts, so one that nobody has used yet starts again when they
//! change. All others say that they are out of date.
use super::*;
use crate::{
    host::terminals::{Change, Contribution},
    terminal::PATH_PREFIX,
};
use portable_pty::CommandBuilder;
use std::collections::BTreeSet;

const REPORT: &str = "gpui:/Environment changes.md";

// The numbers of the API.
const APPEND: u8 = 2;
const PREPEND: u8 = 3;

/// What a shell has from extensions.
#[derive(Default)]
pub(super) struct Added {
    changes: Vec<Change>,
    /// Why it should start again.
    pub(super) stale: Option<String>,
    /// The shell began with another host. An extension that says nothing yet
    /// may only need time to start.
    pub(super) moved: bool,
}

/// Change the environment of a shell that did not start yet.
fn apply(command: &mut CommandBuilder, changes: &[Change]) {
    let get = |command: &CommandBuilder, name: &str| {
        let value = command.get_env(name).unwrap_or_default();
        value.to_string_lossy().into_owned()
    };
    for change in changes {
        let (name, value) = (&change.variable, &change.value);
        // The system has no such variables.
        if name.is_empty() || name.contains(['=', '\0']) || value.contains('\0') {
            continue;
        }
        if name == "PATH" && change.kind == PREPEND {
            let all = get(command, PATH_PREFIX) + value;
            command.env(PATH_PREFIX, all);
        }
        if change.create {
            let value = match change.kind {
                APPEND => get(command, name) + value,
                PREPEND => value.clone() + &get(command, name),
                _ => value.clone(),
            };
            command.env(name, value);
        }
        // The scripts of the shell integration do it after the profile of the
        // shell, which could change the variable.
        if change.scripts {
            let list = match change.kind {
                APPEND => "VSCODE_ENV_APPEND",
                PREPEND => "VSCODE_ENV_PREPEND",
                _ => "VSCODE_ENV_REPLACE",
            };
            let mut all = get(command, list);
            if !all.is_empty() {
                all.push(':');
            }
            all.push_str(&format!("{name}={}", value.replace(':', "\\x3a")));
            command.env(list, all);
        }
    }
}

/// The usual country of a language, for shells that need one.
const COUNTRIES: &str = "af_ZA am_ET be_BY bg_BG ca_ES cs_CZ da_DK de_DE el_GR en_US es_ES et_EE \
    eu_ES fi_FI fr_FR he_IL hr_HR hu_HU hy_AM is_IS it_IT ja_JP kk_KZ ko_KR lt_LT nl_NL no_NO \
    pl_PL pt_BR ro_RO ru_RU sk_SK sl_SI sr_YU sv_SE tr_TR uk_UA zh_CN";

/// A language such as `de` or `zh-cn` as shells write it.
fn shown(locale: &str) -> String {
    let mut parts: Vec<_> = locale.split('-').map(str::to_owned).collect();
    if let Some(country) = parts.get_mut(1) {
        *country = country.to_uppercase();
        return parts.join("_") + ".UTF-8";
    }
    let known = COUNTRIES
        .split(' ')
        .find(|known| known.split('_').next() == Some(locale));
    known.unwrap_or(locale).to_owned() + ".UTF-8"
}

/// The value for `LANG`, if a shell needs one. Many programs write UTF-8, the
/// only thing that terminals show, only if it says so.
fn language(now: Option<&str>, detect: &Value) -> Option<String> {
    let euc = |lang: &str| (lang.split_once(".euc")).is_some_and(|(_, kind)| !kind.is_empty());
    let fits = |lang: &str| lang.ends_with(".UTF-8") || lang.ends_with(".utf8") || euc(lang);
    let wanted = match detect.as_str() {
        Some("on") => true,
        Some("off") => false,
        _ => !now.is_some_and(fits),
    };
    wanted.then(|| shown(&locale::current()))
}

/// The extensions that want something else now.
fn changed<'a>(old: &'a [Change], new: &'a [Change]) -> BTreeSet<&'a str> {
    fn of<'a>(all: &'a [Change], extension: &str) -> Vec<&'a Change> {
        let all = all.iter();
        all.filter(|change| change.extension == extension).collect()
    }
    let all = old
        .iter()
        .chain(new)
        .map(|change| change.extension.as_str());
    all.filter(|extension| of(old, extension) != of(new, extension))
        .collect()
}

fn why(contribution: &Contribution, extensions: &BTreeSet<&str>) -> String {
    let mut text = String::from(
        "The following extensions want to relaunch the terminal to contribute to its environment:",
    );
    for extension in extensions {
        let about = contribution.about.get(*extension);
        text.push_str(&format!("\n- {}", about.map_or(*extension, |text| text)));
    }
    text
}

impl Workbench {
    /// What extensions add to the shells of a folder.
    fn contribution(&self, root: &Path) -> Option<&Contribution> {
        let elsewhere = self.authority().is_some() && !crate::remote::is(root);
        // Those of a virtual folder are only for the shells of its extensions.
        if !self.is_trusted() || self.is_virtual() || elsewhere {
            return None;
        }
        let folders = &self.workspace.project.folders;
        let index = folders.iter().position(|folder| folder.path == root);
        let index = index.unwrap_or_else(|| self.workspace.project.main_index());
        self.terminals.environment.get(index)
    }

    /// The same for the server of the other computer, which does the rest.
    pub(in crate::workbench) fn added_there(&self, root: &Path) -> Value {
        let raw = self.contribution(root).map(|all| all.raw.clone());
        raw.filter(Value::is_array).unwrap_or_else(|| json!([]))
    }

    /// What a shell has from extensions that starts on the other computer now.
    pub(super) fn added(&self, root: &Path) -> Added {
        let changes = self.contribution(root).map(|all| all.changes.clone());
        Added {
            changes: changes.unwrap_or_default(),
            ..Default::default()
        }
    }

    /// Add the variables of extensions to a shell that starts now.
    pub(super) fn contribute(&self, root: &Path, command: &mut CommandBuilder) -> Added {
        let contribution = self.contribution(root);
        let changes = contribution.map_or_else(Vec::new, |all| all.changes.clone());
        let now = command.get_env("LANG").and_then(|lang| lang.to_str());
        if let Some(lang) = language(now, self.terminal_setting("detectLocale")) {
            command.env("LANG", lang);
        }
        command.env_remove(PATH_PREFIX);
        apply(command, &changes);
        Added {
            changes,
            ..Default::default()
        }
    }

    /// Set the language of a terminal that an extension or a task opens.
    pub(super) fn localize(&self, config: &mut host::terminals::Launch) {
        if config.strict || config.custom {
            return;
        }
        let now = match config.env.get("LANG") {
            Some(lang) => lang.clone(),
            None => std::env::var("LANG").ok(),
        };
        if let Some(lang) = language(now.as_deref(), self.terminal_setting("detectLocale")) {
            config.env.insert("LANG".into(), Some(lang));
        }
    }

    pub(in crate::workbench) fn accept_terminal_environment(
        &mut self,
        folders: Vec<Contribution>,
        cx: &mut Context<Self>,
    ) {
        self.terminals.environment = folders;
        let again = self.terminal_setting("environmentChangesRelaunch") != false;
        let shells = self.shells().map(|(id, pane)| {
            let term = pane.terminal.read(cx);
            if !term.runs() {
                // It starts with the new ones when someone presses Enter.
                return (*id, None, false);
            }
            let none = Contribution::default();
            let new = self.contribution(&pane.folder).unwrap_or(&none);
            let mut extensions = changed(&pane.added.changes, &new.changes);
            if pane.added.moved {
                extensions.retain(|extension| new.about.contains_key(*extension));
            }
            let stale = (!extensions.is_empty()).then(|| why(new, &extensions));
            let again = again && stale.is_some() && term.untouched();
            (*id, stale, again)
        });
        for (id, stale, again) in shells.collect::<Vec<_>>() {
            let Some(pane) = self.terminals.panes.get_mut(&id) else {
                continue;
            };
            if again {
                let term = pane.terminal.clone();
                term.update(cx, |term, cx| term.relaunch(cx));
            } else {
                pane.added.stale = stale;
            }
        }
        cx.notify();
    }

    /// What extensions add to the shell in front, as a text to read.
    pub(super) fn show_terminal_environment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let pane = self.current_terminal_id();
        let pane = pane.and_then(|id| self.terminals.panes.get(&id));
        let root = pane.map_or_else(|| self.workspace.root.clone(), |pane| pane.folder.clone());
        let text = self.contribution(&root).map(|all| all.report.clone());
        let text = text.unwrap_or_else(|| "# Terminal Environment Changes".into());
        self.show_text(REPORT, "Environment changes", "markdown", text, w, cx);
    }
}

#[cfg(feature = "smoke")]
impl Workbench {
    /// What extensions set a variable to.
    pub(in crate::workbench) fn terminal_change(&self, name: &str) -> Option<String> {
        let all = self.terminals.environment.first()?;
        let mut all = all.changes.iter();
        Some(all.find(|change| change.variable == name)?.value.clone())
    }

    pub(in crate::workbench) fn stale_terminals(&self) -> Vec<String> {
        let shells = self.shells();
        shells
            .filter_map(|(_, pane)| pane.added.stale.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(extension: &str, kind: u8, variable: &str, value: &str) -> Change {
        Change {
            extension: extension.into(),
            variable: variable.into(),
            value: value.into(),
            kind,
            create: true,
            scripts: false,
        }
    }

    #[test]
    fn changes_go_on_top_of_what_a_shell_has() {
        let mut command = CommandBuilder::new("sh");
        command.env("GPUI_A", "middle");
        apply(
            &mut command,
            &[
                change("x.y", APPEND, "GPUI_A", " end"),
                change("x.y", PREPEND, "GPUI_A", "start "),
                change("x.y", 1, "GPUI_B", "new"),
                change("x.y", 1, "GPUI=C", "never"),
                change("x.y", 1, "GPUI_C", "nev\0er"),
            ],
        );
        let get = |name: &str| command.get_env(name).and_then(|value| value.to_str());
        assert_eq!(get("GPUI_A"), Some("start middle end"));
        assert_eq!(get("GPUI_B"), Some("new"));
        assert_eq!(get("GPUI_C"), None);
        assert_eq!(get(PATH_PREFIX), None);
        let path = |value: &str| change("x.y", PREPEND, "PATH", value);
        apply(&mut command, &[path("/a:"), path("/b:")]);
        let get = |name: &str| command.get_env(name).and_then(|value| value.to_str());
        assert_eq!(get(PATH_PREFIX), Some("/a:/b:"));
    }

    #[test]
    fn a_language_gets_its_country() {
        for (locale, expected) in [
            ("en", "en_US"),
            ("de", "de_DE"),
            ("zh-cn", "zh_CN"),
            ("pt-br", "pt_BR"),
            ("xx", "xx"),
        ] {
            assert_eq!(shown(locale), format!("{expected}.UTF-8"));
        }
    }

    #[test]
    fn scripts_get_a_list() {
        let mut command = CommandBuilder::new("sh");
        let late = |variable: &str, value: &str| Change {
            create: false,
            scripts: true,
            ..change("x.y", PREPEND, variable, value)
        };
        apply(&mut command, &[late("GPUI_A", "/a:"), late("GPUI_B", "b")]);
        let list = command.get_env("VSCODE_ENV_PREPEND");
        assert_eq!(list.unwrap(), "GPUI_A=/a\\x3a:GPUI_B=b");
        assert_eq!(command.get_env("GPUI_A"), None);
    }

    #[test]
    fn a_language_has_to_be_in_utf_8() {
        let get = |now, detect: &str| language(now, &detect.into()).is_some();
        assert!(get(None, "auto"));
        assert!(get(Some("de_DE"), "auto"));
        assert!(!get(Some("de_DE.UTF-8"), "auto"));
        assert!(!get(Some("ja_JP.eucJP"), "auto"));
        assert!(get(Some("ja_JP.euc"), "auto"));
        assert!(get(Some("de_DE.UTF-8"), "on"));
        assert!(!get(None, "off"));
        assert!(language(None, &Value::Null).is_some());
    }

    #[test]
    fn names_the_extensions_that_changed_something() {
        let old = [
            change("a.a", 1, "A", "1"),
            change("b.b", 1, "B", "1"),
            change("c.c", 1, "C", "1"),
        ];
        let new = [
            change("a.a", 1, "A", "1"),
            change("b.b", 1, "B", "2"),
            change("d.d", 1, "D", "1"),
        ];
        let extensions = changed(&old, &new);
        assert_eq!(Vec::from_iter(extensions.clone()), ["b.b", "c.c", "d.d"]);
        assert!(changed(&new, &new).is_empty());
        let mut contribution = Contribution::default();
        let about = "Bee: Sets B".to_owned();
        contribution.about.insert("b.b".into(), about);
        let text = why(&contribution, &extensions);
        assert!(text.ends_with("environment:\n- Bee: Sets B\n- c.c\n- d.d"));
    }
}
