//! Settings that an administrator fixes: what the window and its extensions
//! say about them. `policies` reads them.
use super::*;
use crate::policies::{Policies, RULES};
use gpui_kit::component::input::Rope;
use host::Problem;
use profiles::Part;
use serde_json::Map;
use std::sync::Arc;

pub(super) const DIAGNOSTICS: &str = "workbench.action.showPolicyDiagnostics";
/// Finds them in the settings.
pub(super) const FILTER: &str = "@hasPolicy";
pub(super) const TITLE: &str = "Managed by your organization";
pub(super) const TIP: &str =
    "This setting is managed by your organization and its actual value cannot be changed.";
const HINT: &str = "This setting cannot be applied because it is configured in the system policy.";
const REPORT: &str = "Policy Diagnostics";
const PREVIEW: &str = "markdown.showPreview";
/// Windows doesn't start a program with a variable that is longer.
const LONGEST: usize = 30_000;

#[derive(Default)]
pub(super) struct State {
    /// What the log has.
    logged: Arc<Policies>,
    /// What the extensions know.
    told: Map<String, Value>,
}

/// What is new, for the log.
fn news(old: &Policies, new: &Policies) -> Vec<(usize, String)> {
    let mut lines = vec![];
    for fixed in new.fixed.iter().filter(|one| !old.fixed.contains(one)) {
        let (rule, value) = (fixed.rule, &fixed.value);
        let text = format!(
            "{} is {value} for everybody. The policy {} says so. ({})",
            rule.setting, rule.name, fixed.place
        );
        lines.push((output::INFO, text));
    }
    for fixed in &old.fixed {
        let setting = &fixed.rule.setting;
        if new.get(setting).is_none() {
            lines.push((
                output::INFO,
                format!("No policy decides about {setting} any more."),
            ));
        }
    }
    let faults = new
        .faults
        .iter()
        .filter(|fault| !old.faults.contains(fault));
    lines.extend(faults.map(|fault| (output::WARNING, fault.to_string())));
    lines
}

/// A text in a cell of a table, without a meaning for Markdown.
fn cell(text: &str) -> String {
    let mut cell = String::new();
    for c in text.chars() {
        match c {
            '\r' | '\n' => cell.push(' '),
            c if c.is_ascii_punctuation() && !"-.,:;/()'\"{}%?=+".contains(c) => {
                cell.extend(['\\', c]);
            }
            c => cell.push(c),
        }
    }
    cell
}

fn table(titles: &[&str], rows: impl IntoIterator<Item = Vec<String>>) -> String {
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let mut text = line(titles.iter().map(|title| title.to_string()).collect());
    text += &line(vec!["---".into(); titles.len()]);
    for row in rows {
        text += &line(row.iter().map(|text| cell(text)).collect());
    }
    text + "\n"
}

/// What is fixed and by whom. `default` knows the usual value of a setting.
fn report(policies: &Policies, now: &str, default: impl Fn(&str) -> String) -> String {
    let rows = |rows: &[(&str, &str)]| {
        let rows = rows.iter();
        let rows = rows.map(|(name, value)| vec![name.to_string(), value.to_string()]);
        table(&["Property", "Value"], rows)
    };
    let free = RULES
        .iter()
        .filter(|rule| policies.get(&rule.setting).is_none());
    let free: Vec<_> = free
        .map(|rule| vec![rule.setting.clone(), rule.name.clone()])
        .collect();
    let mut text = format!("# Code GPUI {REPORT}\n\n");
    text += "*WARNING: This file may contain sensitive information.*\n\n";
    text += "## System Information\n\n";
    text += &rows(&[
        ("Generated", now),
        ("Product", concat!("Code GPUI ", env!("CARGO_PKG_VERSION"))),
    ]);
    text += "## Policy-Controlled Settings\n\n### Applied Policy\n\n";
    if policies.fixed.is_empty() {
        text += "*No settings are currently controlled by policies*\n\n";
    } else {
        let fixed = policies.fixed.iter().map(|fixed| {
            let (rule, place) = (fixed.rule, fixed.place.clone());
            vec![rule.setting.clone(), rule.name.clone(), place]
        });
        text += &table(&["Setting Key", "Policy Name", "Policy Source"], fixed);
        for fixed in &policies.fixed {
            let rule = fixed.rule;
            text += &format!("**{}**\n\n", cell(&rule.setting));
            text += &rows(&[
                ("Policy name", &rule.name),
                ("Policy source", &fixed.place),
                ("Default value", &default(&rule.setting)),
                ("Policy value", &fixed.value.to_string()),
            ]);
        }
    }
    if !policies.faults.is_empty() {
        text += "### Ignored Policy\n\n";
        let faults = policies.faults.iter().map(|fault| {
            let name = fault.rule.map_or("All", |rule| &rule.name);
            vec![name.into(), fault.place.clone(), fault.reason.clone()]
        });
        text += &table(&["Policy Name", "Policy Source", "Reason"], faults);
    }
    if !free.is_empty() {
        text += "### Policies That Are Not Set\n\n";
        text += &table(&["Setting Key", "Policy Name"], free);
    }
    text.trim_end().to_owned() + "\n"
}

/// A hint at each setting of a file that a policy overrides. `outer` is where
/// the file has its settings.
fn hints(policies: &Policies, path: &Path, text: &str, outer: Option<&str>) -> Vec<Problem> {
    let fixed = policies.fixed.iter();
    fixed
        .filter_map(|fixed| {
            let keys: Vec<_> = (outer.into_iter()).chain([&*fixed.rule.setting]).collect();
            let (start, value) = settings::files::find(text, &keys)?;
            let place = |at: usize| {
                let before = &text[..at];
                let line = before.rfind('\n').map_or(0, |at| at + 1);
                let character = before[line..].encode_utf16().count();
                (before.matches('\n').count(), character)
            };
            let ((line, character), (end_line, end_character)) = (place(start), place(value.end));
            Some(Problem {
                path: path.into(),
                line,
                character,
                end_line,
                end_character,
                severity: "hint".into(),
                message: HINT.into(),
                tags: vec![1],
                ..Default::default()
            })
        })
        .collect()
}

impl Workbench {
    /// Nobody can change a setting that an administrator fixes.
    pub(super) fn require_free(&self, setting: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.settings.policies.get(setting).is_none(),
            "Unable to write {setting} because it is configured in system policy."
        );
        Ok(())
    }

    /// The settings were read again.
    pub(super) fn follow_policies(&mut self) {
        let policies = self.settings.policies.clone();
        if !Arc::ptr_eq(&policies, &self.managed.logged) {
            for (level, text) in news(&self.managed.logged, &policies) {
                self.log_as(level, text);
            }
            self.managed.logged = policies;
        }
        self.tell_policies();
    }

    /// The start values of a new extension host, unless they are too long.
    pub(super) fn policies_for_host(&mut self) -> String {
        let values = self.settings.policies.values();
        let text = Value::Object(values.clone()).to_string();
        let fits = text.len() < LONGEST;
        self.managed.told = if fits { values } else { Default::default() };
        if fits { text } else { String::new() }
    }

    pub(super) fn tell_policies(&mut self) {
        let now = self.settings.policies.values();
        if self.managed.told != now {
            self.send(json!({"type":"policies","values":now}));
            self.managed.told = now;
        }
    }

    /// Hints for a file with settings.
    pub(super) fn policy_hints(&self, path: &Path, text: &Rope) -> Vec<Problem> {
        let policies = &self.settings.policies;
        if policies.fixed.is_empty() {
            return vec![];
        }
        let project = &self.workspace.project;
        let outer = project.file.as_deref() == Some(path);
        let mut folders = project.folders.iter();
        let is_own = || {
            let shared = settings::profile().map(|dir| dir.join(Part::Settings.file()));
            let mut own = [self.profiles.file(Part::Settings), shared].into_iter();
            own.any(|own| own.is_ok_and(|own| own == path))
        };
        if outer
            || folders.any(|folder| folder.path.join(".vscode/settings.json") == path)
            || is_own()
        {
            let outer = outer.then_some("settings");
            return hints(policies, path, &text.to_string(), outer);
        }
        vec![]
    }

    pub(super) fn show_policy_diagnostics(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let policies = self.settings.policies.clone();
        let default = |key: &str| {
            let mut all = view::preferences::native();
            let item = all.find(|item| item.key == key);
            item.map_or_else(String::new, |item| item.default.to_string())
        };
        let now = format!("{:.0}", jiff::Timestamp::now());
        let text = report(&policies, &now, default);
        let names = std::iter::once(REPORT.to_owned())
            .chain((2..).map(|count| format!("{REPORT} {count}")));
        let is_free = |name: &String| self.tabs.iter().all(|tab| tab.title() != *name);
        let title = names.into_iter().find(is_free).unwrap_or_default();
        let saved = document::FileContents::from_disk(text, Default::default(), None);
        let ix = self.add_doc(None, saved, w, cx);
        if let Some(doc) = self.tabs[ix].doc_mut() {
            doc.address = Some(texts::untitled_key(&title));
            doc.title.clone_from(&title);
        }
        self.set_mode(ix, "markdown".into(), false, cx);
        self.place_tab(ix, Default::default(), w, cx);
        self.start_script_host(w, cx);
        self.preview_report(title, cx);
    }

    /// The preview is there as soon as the extension host knows the text.
    /// Without it, the text says the same.
    fn preview_report(&self, title: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..100 {
                let pause = Duration::from_millis(100);
                cx.background_executor().timer(pause).await;
                let done = this.update(cx, |app, cx| {
                    let tab = app.tabs.get(app.active);
                    if tab.is_none_or(|tab| tab.title() != title) {
                        return true;
                    }
                    let ready = app.palette_entries(cx).any(|(cmd, _)| cmd.id == PREVIEW);
                    if ready {
                        app.execute(PREVIEW);
                    }
                    ready
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policies::tests::policies;

    fn fixed() -> Policies {
        policies(
            json!({"UpdateMode": "none", "ExtensionsAutoUpdateDelay": "x",
            "AllowedExtensions": {"a_b.c|d": true}}),
        )
    }

    #[test]
    fn the_log_has_only_what_changed() {
        let (none, fixed) = (Policies::default(), fixed());
        let lines = news(&none, &fixed);
        let texts: Vec<_> = lines.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(texts.len(), 3);
        assert_eq!(
            texts[0],
            "update.mode is \"none\" for everybody. The policy UpdateMode says so. (test)"
        );
        assert!(lines[2].0 == output::WARNING && texts[2].contains("ExtensionsAutoUpdateDelay"));
        assert!(news(&fixed, &fixed).is_empty());
        let gone = news(&fixed, &none);
        assert_eq!(gone.len(), 2);
        assert_eq!(gone[0].1, "No policy decides about update.mode any more.");
    }

    #[test]
    fn the_report_names_what_is_fixed_ignored_and_free() {
        let text = report(&fixed(), "now", |_| "\"*\"".into());
        for part in [
            "| extensions.allowed | AllowedExtensions | test |",
            "| Policy value | {\"a\\_b.c\\|d\":true} |",
            "| Default value | \"\\*\" |",
            "| ExtensionsAutoUpdateDelay | test |",
            "| extensions.autoUpdate | ExtensionsAutoUpdate |",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        let none = report(&Policies::default(), "now", |_| String::new());
        assert!(none.contains("*No settings are currently controlled by policies*"));
        assert!(!none.contains("Ignored") && none.contains("update.mode"));
    }

    #[test]
    fn hints_are_at_settings_that_do_nothing() {
        let path = Path::new("settings.json");
        let text = "{\n  // 😀\n  \"a\": \"😀\", \"update.mode\": \"start\",\n  \"[x]\": {\"extensions.allowed\": 1},\n}";
        let found = hints(&fixed(), path, text, None);
        let [hint] = &found[..] else {
            panic!("{found:?}");
        };
        let place = (hint.line, hint.character, hint.end_line, hint.end_character);
        assert_eq!(place, (2, 13, 2, 35));
        assert!(hint.is_quiet() && hint.message == HINT);
        let outer = "{\"update.mode\": 1, \"settings\": {\"update.mode\":\n2}}";
        let found = hints(&fixed(), path, outer, Some("settings"));
        assert_eq!((found[0].character, found[0].end_line), (32, 1));
        assert!(hints(&fixed(), path, "{\"update.mode\": ", None).is_empty());
        assert!(hints(&Policies::default(), path, text, None).is_empty());
    }
}
