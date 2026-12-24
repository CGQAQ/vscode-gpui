//! What was searched for in Settings, in Keyboard Shortcuts and in the filters
//! of views. All windows share it.
use super::*;
use anyhow::{Result, ensure};
use search::history::Texts;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};

const FILE: &str = "page-searches.json";
const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// A text counts once it was there for a while.
const PAUSE: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Field {
    Shortcuts,
    Settings,
    Problems,
    Output,
    Comments,
    Tests,
    Console,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(skip_serializing_if = "Texts::is_empty")]
    shortcuts: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    settings: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    problems: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    output: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    comments: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    tests: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    console: Texts,
}

impl Stored {
    fn of(&mut self, field: Field) -> &mut Texts {
        match field {
            Field::Shortcuts => &mut self.shortcuts,
            Field::Settings => &mut self.settings,
            Field::Problems => &mut self.problems,
            Field::Output => &mut self.output,
            Field::Comments => &mut self.comments,
            Field::Tests => &mut self.tests,
            Field::Console => &mut self.console,
        }
    }

    fn read(dir: &Path) -> Result<Self> {
        let file = match File::open(dir.join(FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        ensure!(file.metadata()?.len() <= MAX_BYTES, "{FILE} is too large");
        let mut stored: Self = crate::small_file::read(file)?;
        for field in [
            Field::Shortcuts,
            Field::Settings,
            Field::Problems,
            Field::Output,
            Field::Comments,
            Field::Tests,
            Field::Console,
        ] {
            stored.of(field).check();
        }
        Ok(stored)
    }

    fn change(dir: &Path, change: impl FnOnce(&mut Self)) -> Result<()> {
        fs::create_dir_all(dir)?;
        let _lock = crate::profile_lock::ProfileLock::acquire(
            dir.join("page-searches.lock"),
            "The searches are busy",
        )?;
        // Another window may have searched. A broken file starts anew.
        let mut stored = Self::read(dir).unwrap_or_default();
        change(&mut stored);
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), &stored)?;
        Ok(crate::document::replace(file, &dir.join(FILE))?)
    }
}

#[derive(Default)]
pub(super) struct Searches {
    stored: Option<Stored>,
    /// Counts what was typed, to wait for the end of it.
    typed: usize,
}

impl Searches {
    fn of(&mut self, field: Field) -> &mut Texts {
        let read = || settings::profile().and_then(|dir| Stored::read(&dir));
        let stored = (self.stored).get_or_insert_with(|| read().unwrap_or_default());
        stored.of(field)
    }

    /// An older text, or the next one if the field has an old one.
    fn step(&mut self, field: Field, shown: &str, back: bool) -> Option<String> {
        let texts = self.of(field);
        match back {
            true => texts.step(shown, true),
            false => texts.newer(shown),
        }
    }

    fn save(&mut self, field: Field, change: impl Fn(&mut Texts)) {
        change(self.of(field));
        // Without a file the texts are there until the window closes.
        let _ = settings::profile()
            .and_then(|dir| Stored::change(&dir, |stored| change(stored.of(field))));
    }

    #[cfg(feature = "smoke")]
    pub fn has(&self, text: &str) -> bool {
        self.stored.as_ref().is_some_and(|stored| {
            let texts = serde_json::to_string(stored).unwrap();
            texts.contains(&serde_json::to_string(text).unwrap())
        })
    }

    /// A search that is complete.
    pub fn add(&mut self, field: Field, text: &str) {
        if !text.trim().is_empty() {
            self.save(field, |texts| texts.add(text));
        }
    }

    pub fn forget(&mut self, field: Field) {
        self.save(field, Texts::clear);
    }
}

impl Workbench {
    /// Put an older or a newer search into the field, if there is one.
    pub(super) fn page_history(
        &mut self,
        field: Field,
        input: &Entity<InputState>,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = input.read(cx).value();
        let found = self.searches.step(field, &shown, back);
        let is_found = found.is_some();
        if let Some(text) = found {
            input.update(cx, |input, cx| {
                let end = text.len();
                input.set_value(text, w, cx);
                input.set_selected_range(end..end, cx);
            });
        }
        is_found
    }

    /// Remember what a field has, unless more is typed.
    pub(super) fn note_search(&mut self, field: Field, text: String, cx: &mut Context<Self>) {
        self.searches.typed += 1;
        let typed = self.searches.typed;
        cx.spawn(async move |app, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = app.update(cx, |app, cx| {
                if app.searches.typed != typed {
                    return;
                }
                app.searches.add(field, &text);
                match field {
                    Field::Shortcuts => app.searched_shortcuts(cx),
                    Field::Settings => app.searched_settings(cx),
                    _ => {}
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_share_their_searches() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        assert_eq!(Stored::read(dir)?, Stored::default());
        for text in ["one", "two", "one"] {
            Stored::change(dir, |stored| stored.of(Field::Shortcuts).add(text))?;
        }
        let mut stored = Stored::read(dir)?;
        let back = stored.of(Field::Shortcuts).step("one", true);
        assert_eq!(back.as_deref(), Some("two"));
        fs::write(dir.join(FILE), "{")?;
        assert!(Stored::read(dir).is_err());
        Stored::change(dir, |stored| stored.of(Field::Shortcuts).clear())?;
        assert_eq!(fs::read_to_string(dir.join(FILE))?, "{}");
        Ok(())
    }
}
