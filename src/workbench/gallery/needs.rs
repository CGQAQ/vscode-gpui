//! Extensions that need each other: what is missing, and what goes when one
//! of them goes.
use super::*;
use crate::{
    host::Extension,
    workbench::notices::{
        model::{Act, Button, Level, Notice},
        text::Text,
    },
};

pub(in crate::workbench) const INSTALL: &str = "workbench.extensions.installMissingDependencies";

/// What a message about a missing extension offers.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Help {
    /// Installs this extension, then loads the window again.
    Install(String),
    Reload,
}

/// What to say if an extension can't start without another one, and what
/// helps. `known` is the name of that one if it is here.
fn lack(own: &str, needs: &str, known: Option<&str>) -> (String, Option<(&'static str, Help)>) {
    let start = format!("Cannot activate the '{own}' extension because it depends on");
    if let Some(known) = known {
        let text = format!(
            "{start} the '{known}' extension, which is not loaded. Would you like to reload the window to load the extension?"
        );
        return (text, Some(("Reload Window", Help::Reload)));
    }
    match registry::split(needs).filter(|(publisher, _)| *publisher != "vscode") {
        Some((publisher, name)) => (
            format!(
                "{start} the '{name}' extension from '{publisher}', which is not installed. Would you like to install the extension and reload the window?"
            ),
            Some(("Install and Reload", Help::Install(needs.to_owned()))),
        ),
        None => (format!("{start} an unknown '{needs}' extension."), None),
    }
}

/// Those that directly or indirectly need one of these.
fn dependents<'a>(gone: &[&str], all: &[&'a Extension]) -> Vec<&'a str> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mut found: Vec<&str> = vec![];
    loop {
        let next = all.iter().find(|ext| {
            let known = gone.iter().chain(&found).any(|id| same(id, &ext.id));
            let mut needs = ext.dependencies.iter();
            !known && needs.any(|need| gone.iter().chain(&found).any(|id| same(id, need)))
        });
        let Some(next) = next else {
            return found;
        };
        found.push(&next.id);
    }
}

/// An extension, then those that it needs and the members of its pack.
fn with_needs(id: &str, all: &[&Extension]) -> Vec<String> {
    let mut found = vec![id.to_owned()];
    let mut at = 0;
    while let Some(id) = found.get(at) {
        let ext = all.iter().find(|ext| ext.id.eq_ignore_ascii_case(id));
        let ids = ext.map(|ext| ext.dependencies.iter().chain(&ext.pack));
        for next in ids.into_iter().flatten() {
            let known = |own: &str| own.eq_ignore_ascii_case(next);
            if all.iter().any(|ext| known(&ext.id)) && !found.iter().any(|id| known(id)) {
                found.push(next.clone());
            }
        }
        at += 1;
    }
    found
}

/// IDs that extensions need and that are nowhere.
fn missing<'a>(all: &[&'a Extension], known: impl Fn(&str) -> bool) -> Vec<&'a str> {
    let needs = all.iter().flat_map(|ext| &ext.dependencies);
    let mut ids: Vec<&str> = needs
        .map(String::as_str)
        // Parts of VS Code itself are in no registry.
        .filter(|id| registry::split(id).is_some_and(|(publisher, _)| publisher != "vscode"))
        .filter(|id| !known(id))
        .collect();
    ids.sort_by_key(|id| id.to_ascii_lowercase());
    ids.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    ids
}

impl Workbench {
    fn installed_info(&self) -> Vec<&Extension> {
        let all = self.extensions.iter().chain(&self.gallery.inactive);
        all.filter(|ext| self.is_installed(&ext.id)).collect()
    }

    pub(super) fn needed_with(&self, id: &str) -> Vec<String> {
        with_needs(id, &self.installed_info())
    }

    /// Installed extensions that stop working without this one.
    pub(in crate::workbench) fn dependents_of(&self, id: &str) -> Vec<String> {
        let ids = dependents(&[id], &self.installed_info()).into_iter();
        ids.map(str::to_owned).collect()
    }

    /// The same for those on the other computer.
    pub(in crate::workbench) fn far_dependents(&self, id: &str) -> Vec<String> {
        let all = self.extensions.iter().chain(&self.gallery.inactive);
        let all: Vec<_> = all
            .filter(|ext| self.far_version(&ext.id).is_some())
            .collect();
        let ids = dependents(&[id], &all).into_iter();
        ids.map(str::to_owned).collect()
    }

    /// Installed members of the pack that nothing else needs.
    pub(in crate::workbench) fn members_of(&self, id: &str) -> Vec<String> {
        let all = self.installed_info();
        let Some(pack) = all.iter().find(|ext| ext.id.eq_ignore_ascii_case(id)) else {
            return vec![];
        };
        let listed = |own: &str| pack.pack.iter().any(|id| id.eq_ignore_ascii_case(own));
        let members: Vec<_> = (all.iter())
            .filter(|ext| listed(&ext.id) && !ext.id.eq_ignore_ascii_case(id))
            .collect();
        let mut going = dependents(&[id], &all);
        going.extend((members.iter().map(|ext| &*ext.id)).chain([id]));
        let stays = |ext: &&&Extension| {
            let after = dependents(&[&ext.id], &all);
            (after.iter()).any(|next| !going.iter().any(|own| own.eq_ignore_ascii_case(next)))
        };
        let members = members.iter().filter(|ext| !stays(ext));
        members.map(|ext| ext.id.clone()).collect()
    }

    pub(in crate::workbench) fn missing_dependencies(&self) -> Vec<String> {
        let mut all = self.installed_info();
        all.retain(|ext| !self.explicitly_disabled(&ext.id));
        let known = |id: &str| {
            self.is_installed(id) || self.local_info(id).is_some() || self.is_builtin(id)
        };
        let ids = missing(&all, known).into_iter();
        ids.map(str::to_owned).collect()
    }

    /// An extension can't start, because it needs another one.
    pub(in crate::workbench) fn lacks_extension(
        &mut self,
        id: &str,
        needs: &str,
        cx: &mut Context<Self>,
    ) {
        let name = |id: &str| self.local_info(id).map(|ext| &*ext.name);
        let (text, help) = lack(name(id).unwrap_or(id), needs, name(needs));
        let Some((label, help)) = help else {
            return self.message("error", text, cx);
        };
        let text = phrase(&text).into_owned();
        self.log_as(output::ERROR, text.clone());
        let buttons = vec![Button {
            label: say(label).to_owned(),
            act: Act::Need(help),
        }];
        let notice = Notice::new(Level::Error, Text::plain(text)).with_buttons(buttons);
        self.post(notice, cx);
    }

    pub(in crate::workbench) fn help_extension(
        &mut self,
        help: Help,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = match help {
            Help::Reload => return self.windows_command(windows::RELOAD, w, cx),
            Help::Install(id) => id,
        };
        let busy = self.gallery.installing.is_some();
        let title = "Look up the missing extensions?";
        self.look_up(title, &id, vec![id.clone()], "", w, cx);
        if !busy && self.gallery.installing.is_some() {
            self.gallery.awaited = Some(id);
        }
    }

    pub(super) fn install_missing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ids = self.missing_dependencies();
        if ids.is_empty() {
            let text = "There are no missing dependencies to install.";
            return self.message("info", text, cx);
        }
        self.look_up(
            "Look up the missing extensions?",
            "missing dependencies",
            ids,
            "",
            w,
            cx,
        );
    }
}

/// These extensions, and below each of them what it brings along. An
/// extension that comes again doesn't list its own ones again.
pub(in crate::workbench) fn nested<'a>(
    ids: &'a [String],
    more: impl Fn(&str) -> &'a [String],
) -> Vec<(usize, String)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut found = vec![];
    let mut next: Vec<_> = ids.iter().rev().map(|id| (0, id)).collect();
    while let Some((depth, id)) = next.pop() {
        found.push((depth, id.clone()));
        if seen.insert(id.to_ascii_lowercase()) {
            next.extend(more(id).iter().rev().map(|id| (depth + 1, id)));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_what_helps() {
        let (text, help) = lack("Tool", "other.base", None);
        assert_eq!(
            text,
            "Cannot activate the 'Tool' extension because it depends on the 'base' extension from 'other', which is not installed. Would you like to install the extension and reload the window?"
        );
        let install = Help::Install("other.base".into());
        assert_eq!(help, Some(("Install and Reload", install)));
        let (text, help) = lack("Tool", "other.base", Some("The Base"));
        assert!(text.contains("the 'The Base' extension, which is not loaded."));
        assert_eq!(help, Some(("Reload Window", Help::Reload)));
        // Parts of VS Code and wrong names are in no registry.
        for id in ["vscode.sign-in", "nothing"] {
            let (text, help) = lack("Tool", id, None);
            assert!(text.ends_with(&format!("an unknown '{id}' extension.")));
            assert_eq!(help, None);
        }
    }

    fn extension(id: &str, needs: &[&str]) -> Extension {
        let value =
            json!({"id":id, "name":id, "version":"1.0.0", "commands":[], "dependencies":needs});
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_chain_goes_together_and_a_circle_ends() {
        let all = [
            extension("a.base", &["a.top"]),
            extension("a.middle", &["A.Base"]),
            extension("a.top", &["a.middle"]),
            extension("a.other", &["b.far"]),
        ];
        let all: Vec<_> = all.iter().collect();
        assert_eq!(dependents(&["a.base"], &all), ["a.middle", "a.top"]);
        assert_eq!(dependents(&["b.far"], &all), ["a.other"]);
        assert!(dependents(&["a.other"], &all).is_empty());
    }

    #[test]
    fn an_extension_brings_what_it_needs_and_its_pack() {
        let mut pack = extension("a.pack", &["A.base", "vscode.git"]);
        pack.pack = vec!["a.member".to_owned(), "b.absent".to_owned()];
        let all = [
            pack,
            extension("a.base", &["a.pack"]),
            extension("a.member", &["a.base"]),
            extension("a.other", &["a.pack"]),
        ];
        let all: Vec<_> = all.iter().collect();
        assert_eq!(with_needs("a.pack", &all), ["a.pack", "A.base", "a.member"]);
        assert_eq!(with_needs("a.far", &all), ["a.far"]);
    }

    #[test]
    fn missing_ones_are_listed_once() {
        let all = [
            extension("a.one", &["b.far", "a.two", "vscode.git", "wrong"]),
            extension("a.two", &["B.Far", "b.away"]),
        ];
        let all: Vec<_> = all.iter().collect();
        let known = |id: &str| all.iter().any(|ext| ext.id.eq_ignore_ascii_case(id));
        assert_eq!(missing(&all, known), ["b.away", "b.far"]);
    }

    #[test]
    fn a_repeated_extension_lists_its_own_ones_only_once() {
        let all = [
            ("a", vec!["b", "c"]),
            ("b", vec!["c"]),
            ("c", vec!["a", "d"]),
        ];
        let all =
            all.map(|(id, more)| (id, more.into_iter().map(str::to_owned).collect::<Vec<_>>()));
        let ids = ["A".to_owned(), "b".to_owned()];
        let found = nested(&ids, |id| {
            let own = all.iter().find(|(own, _)| own.eq_ignore_ascii_case(id));
            own.map_or(&[], |(_, more)| more)
        });
        let found: Vec<_> = found.iter().map(|(depth, id)| (*depth, &**id)).collect();
        let rest = [(1, "b"), (2, "c"), (3, "a"), (3, "d"), (1, "c"), (0, "b")];
        assert_eq!(found[0], (0, "A"));
        assert_eq!(found[1..], rest);
    }
}
