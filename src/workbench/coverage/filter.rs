//! Use a single run's test table as the picker snapshot. Numeric indices are
//! meaningful only in that table and only for file/task pairs listing them.
use super::*;
use std::collections::BTreeSet;

pub(in crate::workbench) struct Menu {
    tests: Rc<[CoverageTest]>,
    file: Option<String>,
    included: BTreeSet<usize>,
}

impl Menu {
    pub(in crate::workbench) fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        add(0, "All Tests", "");
        for &i in &self.included {
            let test = &self.tests[i];
            add(i + 1, &test.label, &test.description);
        }
    }
}

impl Coverage {
    pub(super) fn update_rows(&mut self) {
        self.rows = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, report)| {
                self.filter
                    .is_none_or(|test| report.file.tests.contains(&test))
            })
            .map(|(index, _)| index)
            .collect();
        self.list_rows();
    }

    pub(super) fn visible(&self) -> impl Iterator<Item = &Report> {
        self.rows.iter().map(|&i| &self.files[i])
    }

    pub(in crate::workbench) fn filtered_test(&self) -> Option<&CoverageTest> {
        self.tests.get(self.filter?)
    }

    pub(in crate::workbench) fn active_choice(&self) -> usize {
        self.filter.map_or(0, |i| i + 1)
    }

    pub(in crate::workbench) fn can_filter(&self) -> bool {
        self.files.iter().any(|r| !r.file.tests.is_empty())
    }

    pub(in crate::workbench) fn editor_filter(&self, doc: &Document) -> bool {
        self.selection.as_ref().is_some_and(|s| {
            s.editor == doc.editor.downgrade()
                && s.version == doc.version
                && self
                    .visible()
                    .any(|r| r.file.id == s.id && !r.file.tests.is_empty())
        })
    }

    fn menu(&self, file: Option<String>) -> Option<Menu> {
        let included: BTreeSet<_> = self
            .files
            .iter()
            .filter(|r| file.as_ref().is_none_or(|id| *id == r.file.id))
            .flat_map(|r| r.file.tests.iter().copied())
            .filter(|&i| i < self.tests.len())
            .collect();
        (!included.is_empty()).then(|| Menu {
            tests: self.tests.clone(),
            file,
            included,
        })
    }

    fn accepts(&self, menu: &Menu, index: usize) -> bool {
        if !Rc::ptr_eq(&self.tests, &menu.tests)
            || menu.file.as_deref().is_some_and(|id| !self.selected(id))
        {
            return false;
        }
        if index == 0 {
            return true;
        }
        let test = index - 1;
        menu.included.contains(&test)
            && self.files.iter().any(|r| {
                menu.file.as_ref().is_none_or(|id| *id == r.file.id) && r.file.tests.contains(&test)
            })
    }
}

impl Workbench {
    pub(in crate::workbench) fn pick_coverage_test(
        &mut self,
        in_editor: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        let file = if in_editor {
            let Some(selection) = &self.coverage.selection else {
                return self.message("info", "Open a file with test coverage first.", cx);
            };
            Some(selection.id.clone())
        } else {
            None
        };
        if let Some(menu) = self.coverage.menu(file) {
            self.pick(Picker::Coverage(menu), w, cx);
        } else {
            self.message("info", "No per-test coverage available.", cx);
        }
    }

    pub(in crate::workbench) fn choose_coverage_test(
        &mut self,
        menu: Menu,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.coverage.accepts(&menu, index) {
            self.set_coverage_test(index.checked_sub(1), cx);
        }
    }

    pub(super) fn set_coverage_test(&mut self, test: Option<usize>, cx: &mut Context<Self>) {
        if self.coverage.filter == test || (test.is_some() && !self.require_trust_in_folder(cx)) {
            return;
        }
        self.coverage.filter = test;
        self.coverage.update_rows();
        self.sync_coverage(cx);
        cx.notify();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::workbench::coverage) fn report(id: &str, tests: Vec<usize>) -> Report {
        let stamp = Stamp::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("Cargo.toml")
                .as_path(),
        )
        .unwrap();
        Report {
            file: CoverageFile {
                id: id.into(),
                path: id.into(),
                task: "Unit".into(),
                covered: 3,
                total: 4,
                branches: None,
                functions: None,
                tests,
            },
            stamp,
        }
    }

    fn sample() -> Coverage {
        let mut state = Coverage {
            files: [("one", vec![0, 2]), ("two", vec![1, 2]), ("other", vec![])]
                .into_iter()
                .map(|(id, tests)| report(id, tests))
                .collect(),
            tests: (0..3)
                .map(|i| CoverageTest {
                    label: "same label".into(),
                    description: format!("Suite {i}"),
                })
                .collect(),
            ..Default::default()
        };
        state.update_rows();
        state
    }

    #[test]
    fn picker_handles_are_global_even_for_a_sparse_file_selection() {
        let mut state = sample();
        assert_eq!(state.rows, [0, 1, 2]);
        let menu = state.menu(Some("one".into())).unwrap();
        let mut choices = vec![];
        menu.choices(|index, _, description| choices.push((index, description.to_owned())));
        assert_eq!(
            choices,
            [(0, "".into()), (1, "Suite 0".into()), (3, "Suite 2".into())]
        );
        assert!(state.menu(Some("other".into())).is_none());
        assert!(!state.accepts(&menu, 3), "editor is no longer selected");
        state.filter = Some(2);
        state.update_rows();
        assert_eq!(state.rows, [0, 1]);
        assert_eq!(state.active_choice(), 3);
        assert_eq!(state.filtered_test().unwrap().description, "Suite 2");
        state.filter = Some(1);
        state.update_rows();
        assert_eq!(state.rows, [1]);
        state.filter = None;
        state.update_rows();
        assert_eq!(state.rows, [0, 1, 2]);
    }

    #[test]
    fn old_picker_cannot_apply_after_a_rerun_or_removal_of_its_last_matching_report() {
        let mut state = sample();
        let menu = state.menu(None).unwrap();
        assert!(state.accepts(&menu, 0));
        assert!(state.accepts(&menu, 1));
        assert!(!state.accepts(&menu, 4));
        assert!(!sample().accepts(&menu, 1));
        state.files.remove(0);
        state.update_rows();
        assert!(!state.accepts(&menu, 1));
        assert!(state.accepts(&menu, 3));
    }
}
