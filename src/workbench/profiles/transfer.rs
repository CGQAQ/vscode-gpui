//! Extensions in the files of exported profiles. The extension host reads and
//! writes these files. It only gets names, and only the user installs.
use super::*;
use crate::registry;
use serde_json::{Value, json};

/// So many extensions can be reviewed at once.
const MOST: usize = 12;

/// Those that can be looked up: in the registry, not here, and each once.
fn missing(ids: Vec<String>, here: impl Fn(&str) -> bool) -> Vec<String> {
    let mut list: Vec<String> = vec![];
    for id in ids {
        let known = list.iter().any(|own| own.eq_ignore_ascii_case(&id));
        if !known && registry::split(&id).is_some() && !here(&id) {
            list.push(id);
        }
    }
    list
}

impl Workbench {
    /// Answer with the installed extensions of this window.
    pub(in crate::workbench) fn name_own_extensions(&self, request: u64) {
        let ids = self.installed.iter().filter_map(|path| {
            let id = path.file_stem()?.to_str()?;
            let known = self.local_info(id);
            Some(json!({
                "id": known.map_or(id, |ext| &ext.id),
                "name": known.map_or("", |ext| &ext.name),
                "version": known.filter(|_| self.gallery.channels.pinned(id)).map(|ext| &ext.version),
                "preRelease": self.gallery.channels.previews(id),
                "disabled": self.explicitly_disabled(id),
                "everywhere": self.is_everywhere(id),
            }))
        });
        self.reply(request, true, Value::Array(ids.collect()));
    }

    /// Ask about extensions of a profile that the user imported.
    pub(in crate::workbench) fn import_extensions(
        &mut self,
        ids: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ids = missing(ids, |id| self.is_installed(id) || self.is_loaded(id));
        if ids.is_empty() {
            return;
        }
        let rest = match ids.len() {
            0..=MOST => String::new(),
            all => format!(
                "These are the first {MOST} of {all}. Import the profile again for the others.\n\n"
            ),
        };
        ids.truncate(MOST);
        self.look_up(
            "Look up the extensions of this profile?",
            "extensions of a profile",
            ids,
            &rest,
            w,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_only_asks_for_real_names_that_are_not_here() {
        let ids = ["a.one", "A.One", "a.two", "../a.b", "alone", "a.three"];
        let found = missing(ids.map(str::to_owned).into(), |id| id == "a.two");
        assert_eq!(found, ["a.one", "a.three"]);
    }
}
