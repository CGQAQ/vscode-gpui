//! Commands of the Test Coverage view, and what its rows do.
use super::*;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    needs_coverage(id) || matches!(id, OPEN | FILTER | FILTER_EDITOR | CLEAR_FILTER)
}

/// These only make sense while coverage is open.
pub(in crate::workbench) fn needs_coverage(id: &str) -> bool {
    matches!(
        id,
        CLOSE | NEXT | PREVIOUS | INLINE | VIEW | SORT | COLLAPSE | EXPLORER | TOOLBAR
    )
}

impl Coverage {
    /// Draw the rows again after something in them has changed.
    pub(super) fn list_rows(&mut self) {
        let filtered = self.filter.is_some();
        (self.tree).rebuild(&self.files, &self.rows, filtered, self.order);
    }

    pub fn look_for(&mut self, wanted: Option<tree_find::Query>) {
        self.tree.wanted = wanted;
        self.list_rows();
    }

    pub fn function(&self, file: usize, function: usize) -> Option<&tree::Function> {
        match self.tree.functions.get(&self.files.get(file)?.file.id)? {
            Functions::Known(list) => list.get(function),
            _ => None,
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn coverage_context(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let coverage = &self.coverage;
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let report = doc.and_then(|doc| coverage.report(doc));
        let hits = doc.and_then(|doc| coverage.hits(&doc.editor));
        let toolbar = self.settings.get("testing.coverageToolbarEnabled", "") == true;
        [
            ("testing.isTestCoverageOpen", coverage.is_open()),
            ("testing.hasCoverageInFile", report.is_some()),
            (
                "testing.hasPerTestCoverage",
                report.is_some_and(|file| !file.tests.is_empty()),
            ),
            (
                "testing.hasInlineCoverageDetails",
                hits.is_some_and(|hits| !hits.lines.is_empty()),
            ),
            (
                "testing.isCoverageFilteredToTest",
                coverage.filtered_test().is_some(),
            ),
            ("testing.coverageToolbarEnabled", toolbar),
            ("testing.inlineCoverageEnabled", coverage.inline),
        ]
        .into_iter()
    }

    pub(in crate::workbench) fn coverage_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            FILTER | FILTER_EDITOR => self.pick_coverage_test(id == FILTER_EDITOR, w, cx),
            CLEAR_FILTER => self.set_coverage_test(None, cx),
            CLOSE => {
                self.coverage.clear(cx);
                self.test_action("closeCoverage", None, cx);
                cx.notify();
            }
            OPEN | VIEW => {
                self.show_side(Sidebar::Testing, w, cx);
                if !self.coverage.is_open() {
                    // The extension host may still have the report.
                    self.test_action("openCoverage", None, cx);
                }
                self.coverage.closed = false;
                if let Some(focus) = self.coverage.focus.clone() {
                    w.focus(&focus, cx);
                }
            }
            INLINE => {
                self.coverage.inline ^= true;
                self.coverage.paint(cx);
                cx.notify();
            }
            SORT => self.pick(Picker::CoverageOrder, w, cx),
            COLLAPSE => {
                self.coverage.tree.close_all();
                self.coverage.list_rows();
                cx.notify();
            }
            EXPLORER => self.toggle_coverage_setting("testing.showCoverageInExplorer", true, cx),
            TOOLBAR => self.toggle_coverage_setting("testing.coverageToolbarEnabled", false, cx),
            _ => self.go_to_uncovered(id == NEXT, w, cx),
        }
    }

    fn toggle_coverage_setting(&mut self, key: &str, usual: bool, cx: &mut Context<Self>) {
        let on = !self.settings.get(key, "").as_bool().unwrap_or(usual);
        let own = self.settings.workspace.get(key).is_some();
        if let Err(error) = self.write_preference(own, key, json!(on), cx) {
            self.message("error", format!("Could not change {key}. {error:#}"), cx);
        }
    }

    fn go_to_uncovered(&mut self, next: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc) else {
            return;
        };
        let Some(hits) = self.coverage.hits(&doc.editor) else {
            // The key goes through the comments of a file without coverage.
            let id = if next {
                "editor.action.nextCommentThreadAction"
            } else {
                "editor.action.previousCommentThreadAction"
            };
            return self.comment_command(id, false, w, cx);
        };
        let row = doc.current_selection(cx).1.line;
        if let Some(line) = hits.next(row, next) {
            let pos = Pos { line, character: 0 };
            self.set_selection(self.active, pos, pos, cx);
            self.focus_editor(w, cx);
        } else {
            self.message("info", "No uncovered lines in this file.", cx);
        }
    }

    pub(in crate::workbench) fn sort_coverage(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((order, ..)) = Order::ALL.get(index) {
            self.coverage.order = *order;
            self.results.memory.coverage_order = *order;
            self.coverage.list_rows();
            cx.notify();
        }
    }

    pub(in crate::workbench) fn toggle_coverage_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.coverage.tree.rows.get(ix) else {
            return;
        };
        let (kind, open) = (row.kind.clone(), row.open != Some(true));
        self.coverage.tree.set(ix, open);
        if let Kind::File(file) = kind
            && open
        {
            self.load_coverage_functions(file);
        }
        self.coverage.list_rows();
        cx.notify();
    }

    fn load_coverage_functions(&mut self, file: usize) {
        let Some(report) = self.coverage.files.get(file) else {
            return;
        };
        let id = report.file.id.clone();
        let functions = &self.coverage.tree.functions;
        if !matches!(functions.get(&id), None | Some(Functions::Failed(_))) {
            return;
        }
        self.coverage.sequence += 1;
        let request = self.coverage.sequence;
        self.send(json!({
            "type": "testing", "op": "coverageDetails", "id": id, "request": request, "view": true,
        }));
        (self.coverage.tree.functions).insert(id, Functions::Loading(request));
    }

    pub(super) fn coverage_functions(&mut self, details: CoverageDetails, cx: &mut Context<Self>) {
        let CoverageDetails {
            id,
            request,
            entries,
            error,
            ..
        } = details;
        let worker = cx.background_spawn(async move {
            match error {
                Some(error) => Functions::Failed(error),
                None => Functions::Known(tree::functions(&entries)),
            }
        });
        cx.spawn(async move |this, cx| {
            let found = worker.await;
            let _ = this.update(cx, |app, cx| {
                // Another run can have replaced the report in the meantime.
                let slot = app.coverage.tree.functions.get_mut(&id);
                if let Some(slot @ Functions::Loading(_)) = slot
                    && matches!(slot, Functions::Loading(own) if *own == request)
                {
                    *slot = found;
                    app.coverage.list_rows();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Open what a row stands for.
    pub(in crate::workbench) fn pick_coverage_row(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.coverage.tree.rows.get(ix).cloned() else {
            return;
        };
        self.coverage.tree.selected = Some(row.key);
        match row.kind {
            Kind::Folder(_) => self.toggle_coverage_row(ix, cx),
            Kind::File(file) => {
                let id = self.coverage.files[file].file.id.clone();
                self.open_coverage(&id, w, cx);
            }
            Kind::Function(file, function) => {
                let Some(function) = self.coverage.function(file, function) else {
                    return;
                };
                let (start, end) = (function.start, function.end);
                let id = self.coverage.files[file].file.id.clone();
                self.open_coverage(&id, w, cx);
                if self.coverage.selected(&id) {
                    self.set_selection(self.active, start, end, cx);
                }
            }
            Kind::Note => {}
        }
        cx.notify();
    }

    /// Move the selection. Left and right close and open rows.
    pub(in crate::workbench) fn coverage_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let list = list_commands::List::Coverage;
        let key = &event.keystroke;
        let stops = self.stops(list);
        let rows = &self.coverage.tree.rows;
        let Some(last) = rows.len().checked_sub(1) else {
            return false;
        };
        let at = self.coverage.tree.position();
        let next = match key.key.as_str() {
            _ if key.modifiers.modified() => return false,
            key @ ("down" | "up" | "home" | "end" | "pageup" | "pagedown") => {
                match tree_find::step(stops, rows.len(), at, key) {
                    Some(row) => row,
                    None => return false,
                }
            }
            "left" | "right" => {
                let Some(at) = at else { return true };
                let open = key.key == "right";
                if rows[at].open == Some(!open) {
                    self.toggle_coverage_row(at, cx);
                    return true;
                }
                if open {
                    (at + usize::from(rows[at].open == Some(true))).min(last)
                } else {
                    let depth = rows[at].depth;
                    (0..at)
                        .rev()
                        .find(|ix| rows[*ix].depth < depth)
                        .unwrap_or(at)
                }
            }
            "enter" => {
                if let Some(at) = at {
                    self.pick_coverage_row(at, w, cx);
                }
                return true;
            }
            "space" if !self.seeks_in(list) => {
                if let Some(at) = at {
                    match rows[at].open {
                        Some(_) => self.toggle_coverage_row(at, cx),
                        None => self.pick_coverage_row(at, w, cx),
                    }
                }
                return true;
            }
            _ => return self.type_to(list, event, cx),
        };
        self.go_in_coverage(next);
        cx.notify();
        true
    }

    pub(in crate::workbench) fn go_in_coverage(&mut self, row: usize) {
        let tree = &mut self.coverage.tree;
        tree.selected = tree.rows.get(row).map(|row| row.key.clone());
        (self.coverage.scroll).scroll_to_item(row, gpui::ScrollStrategy::Nearest);
    }
}

#[cfg(test)]
mod tests {
    use super::super::filter::tests::report;
    use super::*;

    fn count(covered: u64, total: u64) -> Option<CoverageCount> {
        Some(CoverageCount { covered, total })
    }

    fn entry(name: &str, start: (usize, usize), end: (usize, usize), count: u64) -> CoverageEntry {
        let pos = |(line, character)| Pos { line, character };
        CoverageEntry {
            start: pos(start),
            end: pos(end),
            count,
            declaration: !name.is_empty(),
            name: name.into(),
            missed_branches: 0,
            arms: vec![],
        }
    }

    fn sample() -> Coverage {
        let root = std::env::temp_dir().join("Project");
        let file = |id: &str, path: &str, covered, functions| {
            let mut report = report(id, vec![]);
            report.file.path = root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
            (report.file.covered, report.file.functions) = (covered, functions);
            report
        };
        let mut coverage = Coverage {
            files: vec![
                file("z", "src/zero.js", 0, count(1, 2)),
                file("a", "src/Text/all.js", 4, count(0, 0)),
                file("b", "src/Text/part.js", 2, None),
                file("o", "lib/old/index.js", 1, None),
            ],
            ..Default::default()
        };
        coverage.files[0].file.tests = vec![0];
        coverage.tests = Rc::new([CoverageTest {
            label: "one".into(),
            description: String::new(),
        }]);
        coverage.tree.count(&coverage.files);
        coverage.update_rows();
        coverage
    }

    fn rows(coverage: &Coverage) -> Vec<String> {
        (coverage.tree.rows.iter())
            .map(|row| {
                let sign = match row.open {
                    Some(true) => "-",
                    Some(false) => "+",
                    None => "",
                };
                let total = row.sums.map(|sums| percent(sums.total(), 0));
                let label = row.label.replace('\\', "/");
                format!(
                    "{}{sign}{label} {}",
                    " ".repeat(row.depth),
                    total.unwrap_or_default()
                )
            })
            .collect()
    }

    fn open(coverage: &mut Coverage, label: &str, open: bool) {
        let rows = &coverage.tree.rows;
        let ix = rows.iter().position(|row| row.label == label).unwrap();
        coverage.tree.set(ix, open);
        coverage.list_rows();
    }

    #[test]
    fn files_are_in_their_folders_and_both_have_totals() {
        let mut coverage = sample();
        assert_eq!(
            rows(&coverage),
            [
                "-Project 40%",
                " -lib/old 25%",
                "  index.js 25%",
                " -src 42%",
                "  -Text 75%",
                "   all.js 100%",
                "   part.js 50%",
                "  +zero.js 16%",
            ]
            .map(|row| row
                .replace("16%", "17%")
                .replace("40%", "44%")
                .replace("42%", "50%"))
        );
        open(&mut coverage, "Text", false);
        assert_eq!(rows(&coverage)[4], "  +Text 75%");
        assert_eq!(coverage.tree.rows.len(), 6);
        // The least covered ones are last.
        coverage.order = Order::Coverage;
        coverage.list_rows();
        assert_eq!(rows(&coverage)[1..3], [" -src 50%", "  +Text 75%"]);
        // Opening one after closing all doesn't open the others.
        coverage.tree.close_all();
        coverage.list_rows();
        assert_eq!(rows(&coverage), ["+Project 44%"]);
        open(&mut coverage, "Project", true);
        assert_eq!(rows(&coverage)[1..], [" +src 50%", " +lib/old 25%"]);
    }

    #[test]
    fn one_test_shows_its_files_without_totals() {
        let mut coverage = sample();
        coverage.filter = Some(0);
        coverage.update_rows();
        assert_eq!(rows(&coverage), ["zero.js "]);
    }

    #[test]
    fn functions_are_inside_each_other_and_sorted() {
        let mut coverage = sample();
        open(&mut coverage, "zero.js", true);
        assert_eq!(
            rows(&coverage).last().unwrap(),
            "   Loading Coverage Details... "
        );
        let mut entries = vec![
            entry("late", (8, 0), (9, 0), 0),
            entry("", (1, 0), (2, 0), 1),
            entry("outer", (0, 0), (5, 0), 1),
            entry("", (3, 0), (4, 0), 0),
            entry("inner", (3, 0), (4, 0), 2),
            entry("point", (6, 0), (6, 0), 1),
        ];
        entries[1].arms = [0, 1]
            .map(|count| host::testing::CoverageArm {
                start: Pos::default(),
                end: Pos::default(),
                count,
                point: true,
            })
            .into();
        let known = Functions::Known(tree::functions(&entries));
        coverage.tree.functions.insert("z".into(), known);
        coverage.list_rows();
        let last = |coverage: &Coverage| rows(coverage)[8..].to_vec();
        assert_eq!(last(&coverage), ["   +outer 50%", "   point ", "   late "]);
        open(&mut coverage, "outer", true);
        assert_eq!(last(&coverage)[1], "    inner 0%");
        assert_eq!(
            coverage.function(0, 0).unwrap().sums.unwrap().branches,
            count(1, 2)
        );
        coverage.order = Order::Name;
        coverage.list_rows();
        assert_eq!(
            last(&coverage),
            ["   late ", "   -outer 50%", "    inner 0%", "   point "]
        );
        coverage.order = Order::Coverage;
        coverage.list_rows();
        let order: Vec<_> = (coverage.tree.rows.iter())
            .filter(|row| matches!(row.kind, Kind::Function(..)) && row.depth == 3)
            .map(|row| row.label.as_str())
            .collect();
        assert_eq!(order, ["point", "outer", "late"]);
    }
}
