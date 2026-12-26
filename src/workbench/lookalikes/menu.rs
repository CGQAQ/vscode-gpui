//! The commands that leave characters out, and the list that a hover opens.
use super::*;

pub const CHOOSE: &str = "editor.action.unicodeHighlight.showExcludeOptions";
pub const NO_AMBIGUOUS: &str =
    "editor.action.unicodeHighlight.disableHighlightingOfAmbiguousCharacters";
pub const NO_INVISIBLE: &str =
    "editor.action.unicodeHighlight.disableHighlightingOfInvisibleCharacters";
pub const NO_NOT_ASCII: &str =
    "editor.action.unicodeHighlight.disableHighlightingOfNonBasicAsciiCharacters";
const NOT_IN_COMMENTS: &str = "editor.action.unicodeHighlight.disableHighlightingInComments";
const NOT_IN_STRINGS: &str = "editor.action.unicodeHighlight.disableHighlightingInStrings";

/// The setting that a command turns off.
fn setting(id: &str) -> Option<&'static str> {
    Some(match id {
        NO_AMBIGUOUS => AMBIGUOUS,
        NO_INVISIBLE => INVISIBLE,
        NO_NOT_ASCII => NOT_ASCII,
        NOT_IN_COMMENTS => COMMENTS,
        NOT_IN_STRINGS => STRINGS,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Change {
    /// This character is fine.
    Letter(char),
    /// So are those of a language.
    Language(&'static str),
    /// Do what a command does.
    Off(&'static str),
}

impl Change {
    fn title(&self) -> String {
        match self {
            Self::Letter(letter) if characters::is_invisible(*letter) => format!(
                "Exclude {} (invisible character) from being highlighted",
                named(*letter, "")
            ),
            Self::Letter(letter) => {
                format!("Exclude {} from being highlighted", named(*letter, ""))
            }
            Self::Language(name) => {
                format!("Allow unicode characters that are more common in the language \"{name}\".")
            }
            Self::Off(id) => COMMANDS
                .iter()
                .find(|command| command.0 == *id)
                .map_or("", |command| command.1)
                .into(),
        }
    }
}

/// Ways to leave out one character.
pub struct Menu(Vec<Change>);

impl Menu {
    pub const TITLE: &str = "Configure Unicode Highlight Options";

    fn new(mark: &Mark, rules: &Rules) -> Self {
        let mut changes = vec![];
        if let Reason::Ambiguous(_) = mark.reason {
            let is_usual = |name: &&str| {
                let known = rules.languages.iter().map(String::as_str);
                let all = characters::Ambiguous::new(known.chain([*name]));
                all.twin(mark.letter).is_none()
            };
            changes.extend(
                characters::languages()
                    .filter(is_usual)
                    .map(Change::Language),
            );
        }
        changes.push(Change::Letter(mark.letter));
        match mark.place {
            Inside::Comment => changes.push(Change::Off(NOT_IN_COMMENTS)),
            Inside::String => changes.push(Change::Off(NOT_IN_STRINGS)),
            Inside::Code => {}
        }
        changes.push(Change::Off(match mark.reason {
            Reason::Ambiguous(_) => NO_AMBIGUOUS,
            Reason::Invisible => NO_INVISIBLE,
            Reason::NotAscii => NO_NOT_ASCII,
        }));
        Self(changes)
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (index, change) in self.0.iter().enumerate() {
            add(index, &change.title(), "");
        }
    }

    pub fn submit(&self, item: usize, app: &mut Workbench, cx: &mut Context<Workbench>) {
        if let Some(change) = self.0.get(item) {
            app.leave_out(change, cx);
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn lookalike_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == CHOOSE {
            self.choose_lookalike(arg, w, cx);
        } else {
            self.stop_lookalikes(id, cx);
        }
    }

    /// Turn off one kind of box in every folder.
    pub(in crate::workbench) fn stop_lookalikes(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(key) = setting(id) {
            self.write_lookalikes(key, json!(false), cx);
        }
    }

    fn choose_lookalike(&mut self, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        let marks = editor.and_then(|editor| self.lookalikes.of(editor.entity_id()));
        let Some((editor, marks)) = editor.zip(marks) else {
            return;
        };
        let marks = marks.read(cx);
        let Some(setup) = &marks.setup else {
            return;
        };
        let number = arg["codePoint"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok());
        let mark = match number.and_then(char::from_u32) {
            Some(letter) => Scanner::new(setup.rules.clone())
                .reason(letter)
                .map(|reason| Mark {
                    letter,
                    reason,
                    place: if arg["inComment"] == true {
                        Inside::Comment
                    } else if arg["inString"] == true {
                        Inside::String
                    } else {
                        Inside::Code
                    },
                    range: 0..0,
                }),
            // A key has no character to tell. Take the one at the cursor.
            None => {
                let cursor = editor.read(cx).cursor();
                marks.at(&(cursor..cursor), cx).into_iter().next()
            }
        };
        if let Some(mark) = mark {
            let menu = Menu::new(&mark, &setup.rules);
            self.pick(Picker::Lookalikes(menu), w, cx);
        }
    }

    fn leave_out(&mut self, change: &Change, cx: &mut Context<Self>) {
        match change {
            Change::Off(id) => self.stop_lookalikes(id, cx),
            Change::Letter(letter) => {
                let path = self.active_path().map(Path::to_owned);
                let mut value = self.settings.merged(path.as_deref(), LETTERS);
                value.insert(letter.to_string(), json!(true));
                self.write_lookalikes(LETTERS, value.into(), cx);
            }
            Change::Language(name) => {
                let value = self.settings.mine(LANGUAGES).and_then(Value::as_object);
                let mut value = value.cloned().unwrap_or_default();
                value.insert((*name).into(), json!(true));
                self.write_lookalikes(LANGUAGES, value.into(), cx);
            }
        }
    }

    fn write_lookalikes(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        if let Err(error) = self.write_preference(false, key, value, cx) {
            self.message("error", format!("Could not change {key}. {error:#}"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(letter: char, reason: Reason, place: Inside, languages: &[&str]) -> Vec<String> {
        let mark = Mark {
            letter,
            reason,
            place,
            range: 0..0,
        };
        let rules = Rules {
            languages: languages.iter().map(|name| (*name).to_owned()).collect(),
            ..Rules::default()
        };
        let mut titles = vec![];
        Menu::new(&mark, &rules).choices(|_, title, _| titles.push(title.to_owned()));
        titles
    }

    #[test]
    fn offers_what_would_remove_the_box() {
        assert_eq!(
            titles('а', Reason::Ambiguous('a'), Inside::String, &[]),
            [
                "Allow unicode characters that are more common in the language \"ru\".",
                "Exclude U+0430 \"а\" from being highlighted",
                "Disable highlighting of characters in strings",
                "Disable highlighting of ambiguous characters",
            ]
        );
        assert_eq!(
            titles('\u{200b}', Reason::Invisible, Inside::Comment, &[]),
            [
                "Exclude U+200b (invisible character) from being highlighted",
                "Disable highlighting of characters in comments",
                "Disable highlighting of invisible characters",
            ]
        );
        // Nothing that only one of the languages has.
        let all = titles('～', Reason::Ambiguous('~'), Inside::Code, &["ru"]);
        assert!(all.iter().any(|title| title.contains("\"ja\"")));
        assert_eq!(all.len(), 3);
        assert!(setting(CHOOSE).is_none() && setting(NOT_IN_STRINGS) == Some(STRINGS));
        for id in [CHOOSE, NO_INVISIBLE, NOT_IN_COMMENTS] {
            assert!(handles(id));
        }
    }
}
