//! The brackets of a text that cannot change and has no editor, as in a side
//! of a comparison.
use super::*;

pub struct Still {
    setup: Setup,
    languages: Languages,
    found: RefCell<Found>,
}

impl Still {
    /// The colors of the brackets in a part of the text.
    pub fn styles(
        &self,
        part: &Range<usize>,
        colors: &Colors,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        if !self.setup.colored {
            return vec![];
        }
        let found = self.found.borrow();
        let first = found
            .brackets
            .partition_point(|item| item.range.end <= part.start);
        let inside = found.brackets[first..].iter();
        inside
            .take_while(|item| item.range.start < part.end)
            .filter_map(|item| {
                let color = colors.of(item, self.setup.separate)?;
                Some((item.range.clone(), ink(color)))
            })
            .collect()
    }

    /// Both brackets of the pair at each cursor.
    pub fn at_cursors(&self, cursors: &[(Range<usize>, bool)]) -> Vec<Range<usize>> {
        let pairs = pairs_at(&self.found.borrow(), self.setup.matching, cursors);
        pairs.into_iter().map(|(range, _)| range).collect()
    }

    #[cfg(feature = "smoke")]
    pub fn is_empty(&self) -> bool {
        self.found.borrow().pairs.is_empty()
    }

    /// The text in the brackets or quotes beside a place.
    pub fn inside(&self, text: &str, at: usize) -> Option<Range<usize>> {
        let found = self.found.borrow().inside(at);
        found.or_else(|| find::quoted(text, &self.languages, at))
    }
}

impl Workbench {
    /// Look for the brackets of a text, unless it is known already.
    pub(in crate::workbench) fn find_still(
        &self,
        place: &RefCell<Option<Rc<Still>>>,
        path: Option<&Path>,
        language: &str,
        text: &Rope,
        cx: &mut Context<Self>,
    ) {
        let tab_size = self.settings.indentation(path, language).style.tab_size;
        let setup = self.bracket_setup(path, language, tab_size);
        let mut place = place.borrow_mut();
        if (place.as_ref()).is_some_and(|last| last.setup == setup) {
            return;
        }
        let languages = self.bracket_languages(&setup);
        let needed = setup.needs_pairs() && text.len() <= find::MOST_BYTES;
        let still = Rc::new(Still {
            setup,
            languages: languages.clone(),
            found: Default::default(),
        });
        *place = Some(still.clone());
        if !needed {
            return;
        }
        let text = text.clone();
        let work = cx.background_spawn(async move { find::find(&text.to_string(), &languages) });
        cx.spawn(async move |this, cx| {
            still.found.replace(work.await.unwrap_or_default());
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_without_an_editor_has_colors_and_pairs() {
        let text = "f(a[0]);\ng(1)";
        let pairs = [["(", ")"], ["[", "]"]];
        let language = Language {
            pairs: pairs.map(|pair| pair.map(String::from)).to_vec(),
            ..Default::default()
        };
        let languages = Languages {
            main: "x".into(),
            known: HashMap::from([("x".to_owned(), language)]),
            tab_size: 4,
            grammars: None,
        };
        let still = |colored| Still {
            setup: Setup {
                colored,
                matching: Matching::Always,
                ..Default::default()
            },
            found: RefCell::new(find::find(text, &languages).unwrap()),
            languages: languages.clone(),
        };
        let colors = Colors {
            levels: vec![1, 2],
            ..Default::default()
        };
        let styles = still(true).styles(&(0..8), &colors);
        let ranges: Vec<_> = styles.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [1..2, 3..4, 5..6, 6..7]);
        assert_eq!(styles[0].1, styles[3].1);
        assert_eq!(styles[1].1, styles[2].1);
        assert_ne!(styles[0].1, styles[1].1);
        assert!(still(false).styles(&(0..8), &colors).is_empty());
        let at = |at: usize| still(false).at_cursors(&[(at..at, false)]);
        assert_eq!(at(4), [3..4, 5..6]);
        assert_eq!(at(11), [10..11, 12..13]);
        assert!(at(9).is_empty());
        assert!(still(false).at_cursors(&[(0..4, false)]).is_empty());
        let inside = |at| still(true).inside(text, at);
        assert_eq!(inside(2), Some(2..6));
        assert_eq!(inside(4), Some(4..5));
        assert_eq!(inside(0), None);
    }
}
