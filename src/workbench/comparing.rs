//! Choose what to compare: files, or documents that have no file yet. A
//! comparison with such a document follows what is typed in it.
use super::*;
use diff::Prepared;

pub(super) const UNTITLED: &str = "workbench.files.action.compareNewUntitledTextFiles";
const SCHEME: &str = "untitled:";
const DELAY: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Side {
    File(PathBuf),
    /// An untitled document, by its name.
    Draft(String),
}

impl Side {
    pub fn name(&self) -> String {
        match self {
            Self::File(path) => name(path),
            Self::Draft(name) => name.clone(),
        }
    }

    pub fn uri(&self) -> Option<String> {
        match self {
            Self::File(path) => url::Url::from_file_path(path).ok().map(String::from),
            Self::Draft(name) => Some(format!("{SCHEME}{name}")),
        }
    }

    fn parse(uri: &str) -> Option<Self> {
        if let Some(name) = uri.strip_prefix(SCHEME) {
            return Some(Self::Draft(name.to_owned()));
        }
        let url = url::Url::parse(uri).ok()?;
        (url.scheme() == "file").then(|| url.to_file_path().ok().map(Self::File))?
    }

    fn folder(&self) -> bool {
        matches!(self, Self::File(path) if path.is_dir())
    }
}

#[derive(Default)]
pub(super) struct State {
    /// Chosen with Select for Compare.
    pub first: Option<Side>,
    refresh: Option<Task<()>>,
}

impl Workbench {
    fn side_of(&self, ix: usize) -> Option<Side> {
        let tab = self.tabs.get(ix)?;
        if let Some(path) = tab.path() {
            return Some(Side::File(path.to_owned()));
        }
        let doc = self.model_index(ix).and_then(|ix| self.tabs[ix].doc())?;
        Some(Side::Draft(doc.title.clone()))
    }

    pub(super) fn can_compare(&self, ix: usize) -> bool {
        self.side_of(ix).is_some()
    }

    pub(super) fn draft(&self, name: &str) -> Option<&Document> {
        let docs = self.tabs.iter().filter_map(Tab::doc);
        docs.into_iter()
            .find(|doc| doc.path.is_none() && doc.title == name)
    }

    fn chosen_sides(&self, w: &Window) -> Vec<Side> {
        if let Some(editors) = self.chosen_editors(w) {
            return (editors.into_iter())
                .filter_map(|ix| self.side_of(ix))
                .collect();
        }
        let files = self.chosen_files(w);
        if files.is_empty() {
            return self.side_of(self.active).into_iter().collect();
        }
        files.into_iter().map(Side::File).collect()
    }

    /// Compare two chosen tabs. The first one is on the left.
    pub(super) fn compare_tabs(&mut self, tabs: &[usize], w: &mut Window, cx: &mut Context<Self>) {
        if self.distant_refuses(file_commands::COMPARE_BOTH, cx) {
            return;
        }
        let sides: Vec<_> = tabs.iter().filter_map(|ix| self.side_of(*ix)).collect();
        if let [left, right] = &sides[..] {
            self.compare_sides(left.clone(), right.clone(), Default::default(), w, cx);
        }
    }

    pub(super) fn compare_command(
        &mut self,
        id: &str,
        named: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let listed = self.explorer.focus.is_focused(w) || self.open_editors.focus.is_focused(w);
        let tabs = self.together(self.active);
        if id == file_commands::COMPARE_BOTH && named.is_none() && !listed && tabs.len() == 2 {
            return self.compare_tabs(&tabs, w, cx);
        }
        let sides = match named {
            Some(path) => vec![Side::File(path)],
            None => self.chosen_sides(w),
        };
        if sides.iter().any(Side::folder) {
            return self.message("info", "Only files can be compared.", cx);
        }
        match (id, &sides[..], &self.comparing.first) {
            (file_commands::COMPARE_BOTH, [left, right], _) => {
                self.compare_sides(left.clone(), right.clone(), Default::default(), w, cx);
            }
            (file_commands::COMPARE_BOTH, ..) => {
                self.message("info", "Select two files in Explorer first.", cx);
            }
            (_, [], _) => self.message("info", "Open or select a file first.", cx),
            (file_commands::SELECT, [side, ..], _) => {
                let text = format!("Selected “{}” for comparison.", side.name());
                self.comparing.first = Some(side.clone());
                self.message("info", text, cx);
            }
            (_, [side, ..], Some(first)) => {
                self.compare_sides(first.clone(), side.clone(), Default::default(), w, cx);
            }
            _ => self.message("info", "Select a file for comparison first.", cx),
        }
    }

    /// Open two empty documents, and their comparison next to them.
    pub(super) fn compare_new_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut open = || {
            self.new_file(w, cx);
            self.side_of(self.active)
        };
        let (Some(left), Some(right)) = (open(), open()) else {
            return;
        };
        if let Some(ix) = (0..self.tabs.len()).find(|ix| self.side_of(*ix).as_ref() == Some(&left))
        {
            self.activate(ix, w, cx);
        }
        let beside = host::Placement {
            preview: Some(false),
            preserve_focus: true,
            column: Some(-2),
            ..Default::default()
        };
        self.compare_sides(left, right, beside, w, cx);
    }

    /// Compare again soon after the text of a document without a file changed.
    pub(super) fn draft_changed(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Side::Draft(name)) = self.side_of(ix) else {
            return;
        };
        let uri = format!("{SCHEME}{name}");
        if !(self.tabs.iter()).any(|tab| matches!(tab, Tab::Diff(diff, _) if diff.shows(&uri))) {
            return;
        }
        self.comparing.refresh = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(DELAY).await;
            let shown = this.update(cx, |app, _| {
                let diffs = app.tabs.iter().filter_map(|tab| match tab {
                    Tab::Diff(diff, _) => Some(diff),
                    _ => None,
                });
                let sides = diffs.filter_map(|diff| {
                    let (left, right) =
                        (Side::parse(&diff.original)?, Side::parse(&diff.modified)?);
                    if !matches!((&left, &right), (Side::Draft(_), _) | (_, Side::Draft(_))) {
                        return None;
                    }
                    let rules = app.diff_options(&diff.modified).rules;
                    Some((diff.version, app.source(&left)?, app.source(&right)?, rules))
                });
                sides.collect::<Vec<_>>()
            });
            for (version, left, right, rules) in shown.unwrap_or_default() {
                let task = cx.background_spawn(async move {
                    let (before, _) = left.read()?;
                    let (after, encoding) = right.read()?;
                    anyhow::Ok((Prepared::with(before, after, rules), encoding))
                });
                let result = task.await;
                let _ = this.update(cx, |app, cx| {
                    if let Ok((prepared, encoding)) = result {
                        app.follow_drafts(version, prepared, encoding, cx);
                    }
                });
            }
        }));
    }

    fn follow_drafts(
        &mut self,
        version: u64,
        prepared: Prepared,
        encoding: document::TextEncoding,
        cx: &mut Context<Self>,
    ) {
        let Some(old) = self.comparison(version) else {
            return;
        };
        let mut next = old.renewed(prepared);
        next.encoding = encoding;
        self.replace_comparison(version, next);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_is_found_again_from_its_uri() {
        let file = std::env::temp_dir().join("a b.txt");
        for side in [Side::File(file), Side::Draft("Untitled-3".into())] {
            assert_eq!(Side::parse(&side.uri().unwrap()), Some(side));
        }
        assert_eq!(Side::parse("code-gpui-saved:///a.txt"), None);
        assert_eq!(
            Side::Draft("Untitled-3".into()).uri().as_deref(),
            Some("untitled:Untitled-3")
        );
    }
}
