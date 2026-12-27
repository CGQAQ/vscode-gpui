//! Headings and named places in Markdown cells that links lead to.
use super::*;
#[cfg(feature = "smoke")]
use gpui::Bounds;
use gpui::{App, Pixels, px};
use gpui_kit::component::text::CaretAffinity;
use markdown::mdast::Node;
use regex::Regex;
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

/// In so many frames cells above can still change their heights.
const FRAMES: u8 = 10;
/// A long text can take so long until it has its places.
const READS: Duration = Duration::from_secs(3);
/// Signs that names of headings leave out, as in VS Code.
const SIGNS: &str = "][!/'\"#$%&()*+,.:;<=>?@\\^{|}~`。，、；：？！…—·ˉ¨‘’“”々～‖∶＂＇｀｜〃〔〕〈〉《》「」『』．〖〗【】（）［］｛｝";

static ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)<[a-z][^<>]*?\sid\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).unwrap()
});

/// The name of a heading in links.
fn slug(text: &str) -> String {
    let text = text.trim().to_lowercase();
    let words: Vec<_> = text.split_whitespace().collect();
    let name: String = (words.join("-").chars())
        .filter(|sign| !SIGNS.contains(*sign))
        .collect();
    name.trim_matches('-').to_owned()
}

/// Where a Markdown text has the heading or the element with a name.
fn place(text: &str, name: &str) -> Option<usize> {
    let wanted = slug(name);
    let mut seen = BTreeMap::new();
    let mut nodes: Vec<_> = outline::entries::parse(text).into_iter().rev().collect();
    while let Some(mut node) = nodes.pop() {
        let at = node.position().map_or(0, |place| place.start.offset);
        match &node {
            Node::Heading(_) => {
                let mut title = String::new();
                outline::entries::plain(&node, &mut title);
                let mut id = slug(&title);
                // The second one with the same name has a number.
                let count: &mut usize = seen.entry(id.clone()).or_default();
                if *count > 0 {
                    id = format!("{id}-{count}");
                }
                *count += 1;
                if !wanted.is_empty() && id == wanted {
                    return Some(at);
                }
            }
            Node::Html(html) => {
                for hit in ID.captures_iter(&html.value) {
                    let id = hit.iter().skip(1).flatten().next().unwrap().as_str();
                    if id == name || (!wanted.is_empty() && id == wanted) {
                        return Some(at + hit.get(0).unwrap().start());
                    }
                }
            }
            _ => {}
        }
        let inside = node.children_mut().map(std::mem::take);
        nodes.extend(inside.into_iter().flatten().rev());
    }
    None
}

/// The place in a formatted text that a link leads to.
#[derive(Default)]
pub(super) struct Lead(Option<Goal>);

struct Goal {
    cell: u64,
    at: usize,
    /// How many frames are left.
    left: u8,
    until: Instant,
    /// Where the cell was in the last frame. A text only knows its place in
    /// that one.
    drawn: Option<Pixels>,
    /// Where the page has to be, unless the user scrolls.
    wanted: Option<f32>,
}

impl Lead {
    /// The cell that the page goes to.
    pub(super) fn cell(&self) -> Option<u64> {
        self.0.as_ref().map(|goal| goal.cell)
    }
}

impl Notebook {
    /// Show the heading or the element with this name at the top of the page.
    /// No name is the start of the notebook.
    pub(super) fn go_to_heading(&mut self, name: &str, cx: &mut App) -> bool {
        if name.is_empty() {
            let now = self.scroll.offset();
            self.scroll.set_offset(gpui::point(now.x, px(0.)));
            self.going = None;
            return true;
        }
        let mut cells = self
            .cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.markup);
        let found = cells.find_map(|(index, cell)| Some((index, place(&cell.sent, name)?)));
        let Some((index, mut at)) = found else {
            return false;
        };
        self.unfold_to(index);
        self.going = None;
        let cell = &mut self.cells[index];
        cell.look.input = false;
        let handle = cell.handle;
        if cell.look.editing {
            self.show_text(handle, Some(at));
            return true;
        }
        // Formulas change the text that is shown.
        at = place(&formulas::prepared(&cell.sent), name).unwrap_or(at);
        let state = cell.formatted_text(cx);
        state.update(cx, |state, cx| state.set_hit_testable(true, cx));
        self.follow.lead.0 = Some(Goal {
            cell: handle,
            at,
            left: FRAMES,
            until: Instant::now() + READS,
            drawn: None,
            wanted: None,
        });
        true
    }

    /// After a frame. Whether the page has to be drawn again.
    pub(super) fn follow_lead(&mut self, cx: &mut App) -> bool {
        let Some(mut goal) = self.follow.lead.0.take() else {
            return false;
        };
        let index = (self.cells.iter()).position(|cell| cell.handle == goal.cell);
        let found = index.and_then(|index| {
            let top = self.scroll.top_of(index)?;
            Some((index, top, self.cells[index].formatted.get()?))
        });
        let Some((index, top, state)) = found else {
            return false;
        };
        let steady = self.scroll.steady();
        let moved = (goal.wanted).is_some_and(|wanted| (wanted - steady).abs() > 1.);
        if goal.left == 0 || moved || Instant::now() > goal.until {
            return false;
        }
        if goal.drawn.is_some_and(|place| (place - top).abs() < px(1.))
            && let Some(place) =
                (state.read(cx)).bounds_for_source_offset(goal.at, CaretAffinity::Downstream)
        {
            let now = self.scroll.offset().y;
            let y = now + self.scroll.bounds().top() - place.top();
            let y = y.clamp(-self.scroll.max_offset().y, px(0.));
            goal.wanted = Some(steady + f32::from(y - now));
            goal.left -= 1;
            self.scroll.shift(index, y - now);
        }
        goal.drawn = Some(top);
        self.follow.lead.0 = Some(goal);
        true
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// Where some words of a formatted cell are in the window.
    pub(in crate::workbench) fn words_at(
        &self,
        index: usize,
        words: &str,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let cell = &self.cells[index];
        let at = formulas::prepared(&cell.sent).find(words)? + words.len() / 2;
        let state = cell.formatted_text(cx);
        state.update(cx, |state, cx| state.set_hit_testable(true, cx));
        (state.read(cx)).bounds_for_source_offset(at, CaretAffinity::Downstream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_have_the_names_that_links_use() {
        assert_eq!(slug("  My *first*  Plan: 1.2! "), "my-first-plan-12");
        assert_eq!(slug("Über Größe – 計画。"), "über-größe-–-計画");
        assert_eq!(slug("--a_b--"), "a_b");
        assert_eq!(slug("?!"), "");
    }

    #[test]
    fn links_find_headings_and_named_elements() {
        let text = "# Plan\n\nText <a id='Mark'></a> here\n\n## Plan\n\n<div class=\"x\" id=\"box\">\n\nLast `one`\n===\n";
        let find = |name: &str| place(text, name).map(|at| text[at..].lines().next().unwrap());
        assert_eq!(find("plan"), Some("# Plan"));
        assert_eq!(find("Plan"), Some("# Plan"));
        assert_eq!(find("plan-1"), Some("## Plan"));
        assert_eq!(find("Mark"), Some("<a id='Mark'></a> here"));
        assert_eq!(find("box"), Some("<div class=\"x\" id=\"box\">"));
        assert_eq!(find("last-one"), Some("Last `one`"));
        assert_eq!(find("plan-2"), None);
        assert_eq!(find("!"), None);
    }
}
