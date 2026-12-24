//! What all windows of a profile share about suggestions.
use super::*;
use anyhow::{Result, ensure};
use std::{fs, path::Path};

const FILE: &str = "suggestions.json";
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::workbench) struct Stored {
    /// The panel with details is open.
    pub details: bool,
    /// The width and height of the list, if somebody changed them.
    pub size: Option<(f32, f32)>,
    /// The same for the list in terminals.
    pub terminal_size: Option<(f32, f32)>,
    /// For "editor.suggest.shareSuggestSelections".
    pub memory: Memory,
}

fn read(dir: &Path) -> Result<Stored> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => {
            ensure!(
                file.metadata()?.len() <= MAX_BYTES,
                "The suggestion history is too large"
            );
            let stored: Stored = crate::small_file::read(file)?;
            let fits =
                |(w, h): &(f32, f32)| (1. ..10_000.).contains(w) && (1. ..10_000.).contains(h);
            Ok(Stored {
                size: stored.size.filter(fits),
                terminal_size: stored.terminal_size.filter(fits),
                ..stored
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error.into()),
    }
}

fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<Stored> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("suggestions.lock"),
        "The suggestion history is busy",
    )?;
    // Another window may have changed it. A broken file starts anew.
    let mut state = read(dir).unwrap_or_default();
    change(&mut state);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &state)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(state)
}

impl Stored {
    /// What a list in a terminal needs of it.
    pub fn terminal(&self) -> crate::terminal::suggest::Kept {
        crate::terminal::suggest::Kept {
            details: self.details,
            size: self.terminal_size,
        }
    }

    pub fn load() -> Self {
        settings::profile()
            .and_then(|dir| read(&dir))
            .unwrap_or_default()
    }
}

impl Workbench {
    pub(in crate::workbench) fn store_suggestions(
        &mut self,
        edit: impl Fn(&mut Stored),
        cx: &mut Context<Self>,
    ) {
        match settings::profile().and_then(|dir| change(&dir, &edit)) {
            Ok(stored) => self.completion.stored = stored,
            Err(error) => {
                edit(&mut self.completion.stored);
                self.message(
                    "warn",
                    format!("Could not keep the suggestion state. {error:#}"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(in crate::workbench) fn resize_suggestions(
        &mut self,
        size: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) {
        self.store_suggestions(|stored| stored.size = size, cx);
    }

    fn memory_mode(&self, doc: &Document) -> memory::Mode {
        match self
            .suggest_setting(doc, "editor.suggestSelection")
            .as_str()
        {
            Some("recentlyUsed") => memory::Mode::Recent,
            Some("recentlyUsedByPrefix") => memory::Mode::Prefix,
            _ => memory::Mode::First,
        }
    }

    fn shares_memory(&self, doc: &Document) -> bool {
        self.suggest_flag(doc, "editor.suggest.shareSuggestSelections", false)
    }

    /// The suggestion to select first.
    pub(super) fn remembered_row(&self, model: &Model, doc: &Document, cx: &App) -> usize {
        let memory = match self.shares_memory(doc) {
            true => &self.completion.stored.memory,
            false => &self.completion.memory,
        };
        let place = self.typing_place(doc, cx);
        let mode = self.memory_mode(doc);
        memory.select(mode, doc.language(), &place.leading, place.typed(), model)
    }

    pub(super) fn remember_row(&mut self, model: &Model, ix: usize, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) else {
            return;
        };
        let mode = self.memory_mode(doc);
        if mode == memory::Mode::First {
            return;
        }
        let (language, place) = (doc.language().to_owned(), self.typing_place(doc, cx));
        if self.shares_memory(doc) {
            self.store_suggestions(
                |stored| {
                    stored
                        .memory
                        .keep(mode, &language, place.typed(), model, ix)
                },
                cx,
            );
        } else {
            let memory = &mut self.completion.memory;
            memory.keep(mode, &language, place.typed(), model, ix);
        }
    }

    /// A list that somebody made tiny by accident is hard to notice.
    pub(super) fn keep_menu_size(&mut self, cx: &mut Context<Self>) {
        let least = (self.suggestion_metrics().height * 4.3).ceil();
        if let Some((width, height)) = self.completion.stored.size
            && height < least
        {
            self.store_suggestions(|stored| stored.size = Some((width, least)), cx);
        }
    }

    /// The list has the font of the editor behind it.
    pub(in crate::workbench) fn suggestion_font(&self, cx: &App) -> gpui::Font {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let (path, language) = doc.map_or((None, ""), |doc| (doc.path.as_deref(), doc.language()));
        self.settings.editor_font(path, language, cx)
    }

    /// The font size and row height of the list.
    pub(in crate::workbench) fn suggestion_metrics(&self) -> typography::Metrics {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let (path, language) = doc.map_or((None, ""), |doc| (doc.path.as_deref(), doc.language()));
        let editor = self.metrics(path, language);
        let own = |key, least: f64, normal: f32| {
            let value = self.settings.at(path, key, language).as_f64().unwrap_or(0.);
            if value == 0. {
                normal
            } else {
                value.clamp(least, 1000.) as f32
            }
        };
        typography::Metrics {
            font: own("editor.suggestFontSize", 6., editor.font),
            height: own("editor.suggestLineHeight", 8., editor.height),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_is_shared_and_a_broken_file_starts_anew() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()).unwrap(), Stored::default());
        change(dir.path(), |stored| stored.details = true).unwrap();
        let next = change(dir.path(), |stored| stored.size = Some((500., 200.))).unwrap();
        assert!(next.details && next.size == Some((500., 200.)));
        assert_eq!(read(dir.path()).unwrap(), next);
        fs::write(dir.path().join(FILE), r#"{"size":[-4,1e9]}"#).unwrap();
        assert_eq!(read(dir.path()).unwrap().size, None);
        fs::write(dir.path().join(FILE), "broken").unwrap();
        assert!(read(dir.path()).is_err());
        assert!(!change(dir.path(), |_| {}).unwrap().details);
    }
}
