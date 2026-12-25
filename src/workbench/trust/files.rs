//! Files from folders that nobody trusts, when they come into a trusted
//! window from outside.
use super::*;
use crate::cli::StartupEditor;

/// What happens to files.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Open,
    Aside,
    Ask,
}

fn way(setting: &Value, accepted: bool) -> Way {
    match setting.as_str() {
        Some("open") => Way::Open,
        Some("newWindow") => Way::Aside,
        _ if accepted => Way::Open,
        _ => Way::Ask,
    }
}

const ALWAYS: &str = "Always Open";
const ALWAYS_ASIDE: &str = "Always Open in Restricted Mode";

impl Workbench {
    fn brings_unknown(&self, files: &[PathBuf]) -> bool {
        let Some(known) = self.trust.marker.as_deref() else {
            return false;
        };
        let project = &self.workspace.project;
        self.trust.trusted
            && !self.trust.off
            && files.iter().any(|file| {
                // Nobody may look there before the user allows it.
                if crate::unc::refused(file).is_some() {
                    return true;
                }
                let file = workspace::canonicalize(file).unwrap_or_else(|_| file.clone());
                project.folder(&file).is_none() && !folders::trusts(known, &file)
            })
    }

    /// Goes on with files from a dialog, the command line or another program,
    /// unless the user wants them somewhere else or not at all.
    pub(in crate::workbench) fn let_in(
        &mut self,
        files: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
        open: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let way = way(
            &windows::preferences(cx)[settings::FILES],
            self.trust.memory.outside,
        );
        if way == Way::Open || !self.brings_unknown(&files) {
            return open(self, files, w, cx);
        }
        #[cfg(feature = "smoke")]
        if services::smoke_test() && !self.trust.asks {
            return open(self, files, w, cx);
        }
        if way == Way::Aside {
            return self.open_in_empty_window(files, cx);
        }
        let place = match Scope::of(&self.workspace.project) {
            Scope::Window => "window",
            _ => "workspace",
        };
        let question = format!("Do you want to allow untrusted files in this {place}?");
        let detail = format!(
            "You are trying to open untrusted files in a {place} which is trusted.\n\n{}\n\nIf you don't want them here, open them in Restricted Mode in a new window, because the files may be malicious.",
            names(&files)
        );
        let answers = [
            "Open",
            "Open in Restricted Mode",
            ALWAYS,
            ALWAYS_ASIDE,
            "Cancel",
        ];
        self.ask_about_trust(
            &question,
            &detail,
            &answers,
            w,
            cx,
            move |app, answer, w, cx| {
                let keep = match answer {
                    2 => Some("open"),
                    3 => Some("newWindow"),
                    _ => None,
                };
                if let Some(value) = keep {
                    app.set_preference(false, settings::FILES, json!(value), cx);
                }
                match answer {
                    0 | 2 => {
                        app.remember_trust(|memory| memory.outside = true, cx);
                        open(app, files, w, cx);
                    }
                    1 | 3 => app.open_in_empty_window(files, cx),
                    _ => {}
                }
            },
        );
    }
}

impl Workbench {
    /// The files of a start that can open right away, and those that need an
    /// answer first. A terminal that waits for its files gets them at once.
    pub(in crate::workbench) fn known_startup(
        &self,
        files: Vec<StartupEditor>,
        waits: bool,
    ) -> (Vec<StartupEditor>, Vec<StartupEditor>) {
        if waits {
            return (files, vec![]);
        }
        files.into_iter().partition(|file| match file {
            StartupEditor::File(path, _) => !self.brings_unknown(std::slice::from_ref(path)),
            StartupEditor::Diff(..) | StartupEditor::Merge(_) => true,
        })
    }

    pub(in crate::workbench) fn let_in_startup(
        &mut self,
        files: Vec<StartupEditor>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = files.iter().map(|file| file.path().to_owned()).collect();
        self.let_in(paths, w, cx, move |app, _, w, cx| {
            for file in files {
                if let StartupEditor::File(path, position) = file {
                    app.open_file(&path, position, w, cx);
                }
            }
        });
    }
}

/// The first files of a list for a question.
fn names(files: &[PathBuf]) -> String {
    const MOST: usize = 8;
    let mut lines: Vec<_> = files
        .iter()
        .take(MOST)
        .map(|file| workspace::full_label(file))
        .collect();
    match files.len().saturating_sub(MOST) {
        0 => {}
        1 => lines.push("1 more file".into()),
        more => lines.push(format!("{more} more files")),
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_counts_more_than_an_earlier_answer() {
        assert_eq!(way(&Value::Null, false), Way::Ask);
        assert_eq!(way(&json!("prompt"), true), Way::Open);
        assert_eq!(way(&json!("open"), false), Way::Open);
        assert_eq!(way(&json!("newWindow"), true), Way::Aside);
        assert_eq!(way(&json!("other"), false), Way::Ask);
    }

    #[test]
    fn long_lists_end_with_a_count() {
        let files = |count| (0..count).map(|ix| PathBuf::from(format!("{ix}.txt")));
        assert_eq!(names(&files(2).collect::<Vec<_>>()), "0.txt\n1.txt");
        let lines = |count| names(&files(count).collect::<Vec<_>>());
        assert!(lines(8).ends_with("7.txt"));
        assert!(lines(9).ends_with("7.txt\n1 more file"));
        assert!(lines(11).ends_with("7.txt\n3 more files"));
    }
}
