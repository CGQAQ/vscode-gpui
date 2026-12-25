//! What a window keeps of a Search Editor until the next start: a text that is
//! not saved, or else only the search.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Kept {
    /// The first lines of a file for this search.
    pub header: String,
    /// Where the matches are in a text that is not saved.
    marks: Vec<(usize, usize)>,
}

impl Kept {
    /// A saved window can hold anything. Keep what is inside of the text.
    fn marks(&self, text: &str) -> Vec<Range<usize>> {
        let mut last = 0;
        let marks = self.marks.iter().map(|&(start, end)| start..end);
        let fits = marks.filter(|mark| {
            let fits = last <= mark.start && text.get(mark.clone()).is_some();
            last = if fits { mark.end } else { last };
            fits
        });
        fits.collect()
    }
}

impl Editor {
    pub fn kept(&self) -> Kept {
        let marks = self.marks.iter().filter(|_| self.dirty);
        Kept {
            header: self.header.clone(),
            marks: marks.map(|mark| (mark.start, mark.end)).collect(),
        }
    }

    /// The contents of the file as they were read.
    pub fn saved(&self) -> document::FileContents {
        self.saved.clone().unwrap_or_default()
    }

    /// Remember the search for the next start.
    pub(super) fn note(&mut self, cx: &gpui::App) {
        self.header = format::header(&self.search.settings(cx));
    }
}

impl Workbench {
    /// Open a search again. A text comes with the contents of its file.
    pub(in crate::workbench) fn recall_search_editor(
        &mut self,
        path: Option<&Path>,
        kept: &Kept,
        text: Option<(String, document::FileContents)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let (mut query, _) = format::parse(&kept.header).ok()?;
        query.editor.as_mut()?.path = path.map(Path::to_owned);
        let (text, saved) = match text {
            Some((text, saved)) => (text, Some(saved)),
            None => (String::new(), None),
        };
        let marks = kept.marks(&text);
        let mut page = self.new_search_page(query, text, w, cx);
        page.marks = Rc::new(marks);
        page.dirty = saved.is_some();
        page.saved = saved.filter(|_| path.is_some());
        self.tabs.push(Tab::Search(Box::new(page)));
        Some(self.tabs.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_that_do_not_fit_are_left_out() {
        let kept = Kept {
            marks: vec![(0, 1), (1, 3), (0, 1), (3, 5), (4, 3), (5, 9)],
            ..Default::default()
        };
        assert_eq!(kept.marks("aé bcd"), [0..1, 1..3, 3..5]);
        assert!(kept.marks("").is_empty());
        let text = serde_json::to_string(&kept).unwrap();
        assert!(serde_json::from_str::<Kept>(&text).unwrap() == kept);
    }
}
