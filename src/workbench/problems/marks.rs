//! A file with errors or warnings has their color and number wherever lists
//! of files show it. The folders around it have a dot.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Mark {
    pub error: bool,
    /// In the file itself. A folder has none of its own.
    pub count: usize,
}

impl Mark {
    pub fn color(self, surface: u32, cx: &App) -> Option<u32> {
        let id = match self.error {
            true => "list.errorForeground",
            false => "list.warningForeground",
        };
        theme::named_color(cx, id, surface)
    }

    /// The number beside a file. A folder has none.
    pub fn badge(self) -> Option<String> {
        match self.count {
            0 => None,
            1..=9 => Some(self.count.to_string()),
            _ => Some("9+".to_owned()),
        }
    }

    pub fn words(self) -> String {
        match self.count {
            0 => say("Contains emphasized items").to_owned(),
            1 => say("1 problem in this file").to_owned(),
            count => phrase(&format!("{count} problems in this file")).into_owned(),
        }
    }
}

/// The marks of all files with problems and of the folders around them.
pub(in crate::workbench) fn marks(problems: &[Problem]) -> HashMap<PathBuf, Mark> {
    let mut marks: HashMap<PathBuf, Mark> = HashMap::new();
    for problem in problems {
        let error = problem.severity == "error";
        if !error && problem.severity != "warn" {
            continue;
        }
        if !marks.contains_key(&problem.path) {
            marks.insert(problem.path.clone(), Mark::default());
        }
        let mark = marks.get_mut(&problem.path).expect("just added");
        let news = mark.count == 0 || error && !mark.error;
        mark.count += 1;
        mark.error |= error;
        // The folders only change with the first one, and the first error.
        if news {
            for folder in problem.path.ancestors().skip(1) {
                let around = marks.entry(folder.to_owned()).or_default();
                around.error |= error;
            }
        }
    }
    marks
}

impl Workbench {
    /// What the problems of a file, or in a folder, do to its row.
    pub(in crate::workbench) fn problem_mark(&self, path: &Path) -> Option<Mark> {
        let mark = self.problem_view.marks.get(path)?;
        // The name of a single folder is the title of the view.
        let project = &self.workspace.project;
        if project.is_root(path) && !project.multi() {
            return None;
        }
        let on = |key| self.settings.at(Some(path), key, "") != false;
        (on("problems.visibility") && on("problems.decorations.enabled")).then_some(*mark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(path: &str, severity: &str) -> Problem {
        serde_json::from_value(json!({"path": path, "modelVersionId": null, "line": 0,
            "character": 0, "endLine": 0, "endCharacter": 1, "severity": severity,
            "message": "", "source": null, "code": null}))
        .unwrap()
    }

    #[test]
    fn folders_take_the_color_but_not_the_number() {
        let found = marks(&[
            problem("top/one/a.rs", "warn"),
            problem("top/one/a.rs", "info"),
            problem("top/one/a.rs", "warn"),
            problem("top/two/b.rs", "warn"),
            problem("top/two/b.rs", "error"),
            problem("top/three/c.rs", "hint"),
        ]);
        let mark = |path: &str| found.get(Path::new(path)).copied();
        let seen = |error, count| Some(Mark { error, count });
        assert_eq!(mark("top/one/a.rs"), seen(false, 2));
        assert_eq!(mark("top/one"), seen(false, 0));
        assert_eq!(mark("top/two/b.rs"), seen(true, 2));
        assert_eq!(mark("top/two"), seen(true, 0));
        assert_eq!(mark("top"), seen(true, 0));
        assert_eq!(mark("top/three"), None);
    }

    #[test]
    fn the_number_ends_at_nine() {
        let badge = |count| Mark { error: true, count }.badge();
        assert_eq!(badge(0), None);
        assert_eq!(badge(9).as_deref(), Some("9"));
        assert_eq!(badge(10).as_deref(), Some("9+"));
    }
}
