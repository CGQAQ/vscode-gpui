//! Detects the language of texts that have none. New files follow what is
//! typed until somebody chooses a language.
use super::*;
use document::guess::{Biases, guess};
use std::collections::BTreeSet;

pub(crate) const DETECT: &str = "editor.detectLanguage";
pub(super) const DETECT_CELL: &str = "notebook.cell.detectLanguage";
pub(super) const KEY: &str = "alt-shift-d";
const ENABLED: &str = "workbench.editor.languageDetection";
const HISTORY: &str = "workbench.editor.historyBasedLanguageDetection";
const PREFER_HISTORY: &str = "workbench.editor.preferHistoryBasedLanguageDetection";
pub(super) const HINTS: &str = "workbench.editor.languageDetectionHints";
const PLAIN: &str = "plaintext";
/// The time without a change before the text is looked at.
pub(super) const PAUSE: Duration = Duration::from_millis(600);

/// A state of a text: its editor, its version and its language.
type Seen = (u64, u64, String);

#[derive(Default)]
pub(super) struct Detection {
    /// Languages of files that were in front since the window opened.
    used: BTreeSet<String>,
    seen: Option<Seen>,
    task: Option<Task<()>>,
    /// The text of an editor looks like another language than the chosen one.
    hint: Option<(u64, &'static str)>,
    pub(super) cells: notebook::languages::Looks,
}

/// What to do with a language that was found.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    Take,
    Offer,
}

/// Whether to look at a text at all. `file` is its path.
fn wanted(
    file: Option<&Path>,
    language: &str,
    chosen: bool,
    enabled: bool,
    hints: bool,
) -> Option<Use> {
    let open = file.is_none_or(|path| path.extension().is_none() && language == PLAIN);
    if open && !chosen && enabled {
        return Some(Use::Take);
    }
    (file.is_none() && hints).then_some(Use::Offer)
}

fn differs(found: &str, language: &str) -> bool {
    found != language && !(found == "json" && language == "jsonc")
}

impl Workbench {
    /// Languages of the files that are in use get a preference.
    fn language_biases(&self) -> Biases {
        let mut all = Biases::new();
        if self.settings.get(HISTORY, "") == false {
            return all;
        }
        let mut add = |languages: BTreeSet<String>, more: f64| {
            for id in languages.into_iter().filter(|id| id != PLAIN) {
                *all.entry(id).or_default() += more;
            }
        };
        let language = |path: &Path| document::language(path).to_owned();
        add(self.detection.used.clone(), 7.);
        let rows = self.workspace.rows();
        add(rows.iter().map(|row| language(&row.path)).collect(), 5.);
        let opened = self.quick.opened.iter();
        let opened = opened.filter_map(|visit| match visit {
            quick_access::history::Visit::File(path) => Some(language(path)),
            quick_access::history::Visit::Tab(_) => None,
        });
        add(opened.collect(), 4.);
        all
    }

    pub(super) fn guess_language(&self, text: &str) -> Option<&'static str> {
        let first = self.settings.get(PREFER_HISTORY, "") == true;
        guess(text, &self.language_biases(), first)
    }

    /// Call this while drawing: texts change in many places.
    pub(super) fn sync_detection(&mut self, cx: &mut Context<Self>) {
        self.sync_cell_languages(cx);
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let Some(doc) = doc else {
            self.detection.seen = None;
            self.detection.hint = None;
            self.detection.task = None;
            return;
        };
        let language = doc.language();
        let is_seen = |(view, version, id): &Seen| {
            *view == doc.view_id && *version == doc.version && id == language
        };
        if self.detection.seen.as_ref().is_some_and(is_seen) {
            return;
        }
        let seen = (doc.view_id, doc.version, language.to_owned());
        let path = doc.path.as_deref();
        if path.is_some() && language != PLAIN && !self.detection.used.contains(language) {
            self.detection.used.insert(language.to_owned());
        }
        let chosen = doc.mode.is_some() && !doc.guessed;
        let enabled = self.settings.at(path, ENABLED, language) != false;
        let hints = self.settings.whole(None, HINTS, "")["untitledEditors"] != false;
        let writable = doc.readonly.is_none() && !doc.preloaded;
        let wanted = wanted(path, language, chosen, enabled, hints).filter(|_| writable);
        let same = |(view, _, id): &Seen| *view == seen.0 && *id == seen.2;
        if wanted != Some(Use::Offer) || !self.detection.seen.as_ref().is_some_and(same) {
            self.detection.hint = None;
        }
        self.detection.seen = Some(seen.clone());
        self.detection.task = wanted.map(|what| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let read = this.read_with(cx, |app, _| {
                    let doc = app.tabs.get(app.active).and_then(Tab::doc)?;
                    let first = app.settings.get(PREFER_HISTORY, "") == true;
                    Some((doc.text.clone(), app.language_biases(), first))
                });
                let Ok(Some((text, biases, first))) = read else {
                    return;
                };
                let found = cx
                    .background_executor()
                    .spawn(async move { guess(&text, &biases, first) })
                    .await;
                this.update(cx, |app, cx| app.finish_detection(seen, what, found, cx))
                    .ok();
            })
        });
    }

    fn finish_detection(
        &mut self,
        seen: Seen,
        what: Use,
        found: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let ix = self.active;
        if self.detection.seen.as_ref() != Some(&seen) {
            return;
        }
        let found = found.filter(|id| differs(id, &seen.2));
        match (what, found) {
            (Use::Take, Some(id)) => {
                self.take_language(ix, id, cx);
                let name = document::languages::title(id);
                let text = format!(
                    "Language {name} was automatically detected and set as the language mode."
                );
                self.announce(text, cx);
            }
            (Use::Take, None) => {}
            (Use::Offer, _) => {
                self.detection.hint = found.map(|id| (seen.0, id));
                cx.notify();
            }
        }
    }

    /// Set a language that nobody chose, so that it can change again.
    pub(super) fn take_language(&mut self, ix: usize, id: &str, cx: &mut Context<Self>) {
        let doc = self.tabs.get(ix).and_then(Tab::doc);
        let guessed = doc.is_some_and(|doc| {
            let named = doc.path.as_deref().and_then(Path::extension).is_some();
            !named && (doc.mode.is_none() || doc.guessed)
        });
        self.set_mode(ix, id.into(), true, cx);
        if let Some(doc) = self.tabs.get_mut(ix).and_then(Tab::doc_mut) {
            doc.guessed = guessed;
        }
    }

    /// The language that the text in front looks like, for the status bar.
    pub(super) fn offered_language(&self) -> Option<&'static str> {
        let (view, id) = self.detection.hint?;
        let doc = self.tabs.get(self.active).and_then(Tab::doc)?;
        (doc.view_id == view).then_some(id)
    }

    pub(super) fn detect_language(&mut self, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(doc) = self.tabs.get(ix).and_then(Tab::text) else {
            return;
        };
        let path = doc.path.as_deref();
        let named = path.map(document::language).filter(|id| *id != PLAIN);
        let text = doc.text.clone();
        match named.or_else(|| self.guess_language(&text)) {
            Some(id) => self.take_language(ix, id, cx),
            None => self.message("warn", "Unable to detect editor language", cx),
        }
    }
}

pub(super) fn preferences() -> impl Iterator<Item = host::Preference> {
    let row = |key: &str, title: &str, help: &str, on: bool| host::Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "boolean".into(),
        default: json!(on),
        ..Default::default()
    };
    let rows = [
        host::Preference {
            scope: "language-overridable".into(),
            ..row(
                ENABLED,
                "Workbench · Editor: Language Detection",
                "Detect the language of new files, and of files without an ending, from their text. Turn it off for one language to keep that language once a file has it.",
                true,
            )
        },
        row(
            HISTORY,
            "Workbench · Editor: History Based Language Detection",
            "Prefer languages of files that you use here. This helps with short texts.",
            true,
        ),
        row(
            PREFER_HISTORY,
            "Workbench · Editor: Prefer History Based Language Detection",
            "Let the languages of files that you use here decide first.",
            false,
        ),
        host::Preference {
            kind: "object".into(),
            default: json!({"untitledEditors": true, "notebookEditors": true}),
            collection: Some(Box::new(host::PreferenceCollection {
                fields: vec![
                    row(
                        "untitledEditors",
                        "New Files",
                        "Show it for files that are not saved yet",
                        true,
                    ),
                    row(
                        "notebookEditors",
                        "Notebooks",
                        "Show it for cells of notebooks",
                        true,
                    ),
                ],
                ..Default::default()
            })),
            ..row(
                HINTS,
                "Workbench · Editor: Language Detection Hints",
                "Show a light bulb if a text looks like another language than the one you chose, in the status bar or beside the language of a cell.",
                true,
            )
        },
    ];
    rows.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_texts_without_a_chosen_language_change_by_themselves() {
        let file = |path: &'static str| Some(Path::new(path));
        for (path, language, chosen, expected) in [
            (None, PLAIN, false, Some(Use::Take)),
            (None, "python", false, Some(Use::Take)),
            (None, PLAIN, true, Some(Use::Offer)),
            (file("LICENSE"), PLAIN, false, Some(Use::Take)),
            (file("notes.txt"), PLAIN, false, None),
            (file("Makefile"), "makefile", false, None),
            (file("LICENSE"), PLAIN, true, None),
        ] {
            assert_eq!(wanted(path, language, chosen, true, true), expected);
        }
        assert_eq!(wanted(None, PLAIN, false, false, true), Some(Use::Offer));
        assert_eq!(wanted(None, PLAIN, true, true, false), None);
    }

    #[test]
    fn json_with_comments_stays_as_it_is() {
        assert!(differs("json", PLAIN) && differs("jsonc", "json"));
        assert!(!differs("json", "jsonc") && !differs("css", "css"));
    }
}
