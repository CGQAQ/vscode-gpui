//! What a view shows while it has nothing else: texts, links and buttons of
//! the workbench and of extensions.
use super::*;
use crate::host::StatusPart;
use serde::Deserialize;

/// Where a part goes that names no place, as in VS Code.
const GROUP: &str = "9_more";
const ORDER: f64 = 5.;

#[derive(Debug, Deserialize)]
pub struct Item {
    view: String,
    group: Option<String>,
    order: Option<f64>,
    pub lines: Vec<Line>,
    /// Commands of this part can run.
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Line {
    pub button: bool,
    pub nodes: Vec<Node>,
}

impl Line {
    /// Without icons and links.
    pub fn text(&self) -> String {
        self.nodes.iter().map(Node::text).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Node {
    pub parts: Vec<StatusPart>,
    pub href: Option<String>,
    pub title: Option<String>,
    pub look: Option<Look>,
}

impl Node {
    pub fn text(&self) -> String {
        let texts = self.parts.iter().filter_map(|part| match part {
            StatusPart::Text { text } => Some(&**text),
            StatusPart::Icon { .. } => None,
        });
        texts.collect()
    }
}

/// How a walkthrough shows a part of its text.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Bold,
    Italic,
    Code,
}

/// Something of a paragraph, with the node that it belongs to.
#[derive(Debug, PartialEq)]
pub(super) enum Piece<'a> {
    Text(usize, &'a str),
    Icon(usize, &'a StatusPart),
}

#[derive(Default)]
pub(super) struct Contents {
    items: Vec<Item>,
    pub glyphs: BTreeMap<char, Vec<u8>>,
    /// Where the first word of each link is that works.
    #[cfg(feature = "smoke")]
    pub links: std::rc::Rc<std::cell::RefCell<BTreeMap<String, gpui::Bounds<gpui::Pixels>>>>,
}

impl Item {
    /// A part of the workbench itself: texts, and buttons with their command.
    pub fn own(group: &str, order: f64, lines: &[(&str, &str)]) -> Self {
        let lines = lines.iter().map(|(text, command)| Line {
            button: !command.is_empty(),
            nodes: vec![Node::own(text, command)],
        });
        Self::with(group, order, lines.collect())
    }

    /// One text of the workbench itself, with links for the parts that have
    /// a command.
    pub fn sentence(group: &str, order: f64, parts: &[(&str, &str)]) -> Self {
        let nodes = parts.iter().map(|(text, command)| Node::own(text, command));
        let line = Line {
            button: false,
            nodes: nodes.collect(),
        };
        Self::with(group, order, vec![line])
    }

    fn with(group: &str, order: f64, lines: Vec<Line>) -> Self {
        Self {
            view: String::new(),
            group: Some(group.to_owned()).filter(|group| !group.is_empty()),
            order: Some(order),
            lines,
            enabled: true,
        }
    }

    /// Where it is among the others.
    pub fn place(&self) -> (&str, f64) {
        let group = self.group.as_deref().unwrap_or(GROUP);
        (group, self.order.unwrap_or(ORDER))
    }
}

impl Node {
    fn own(text: &str, command: &str) -> Self {
        Self {
            parts: vec![StatusPart::Text {
                text: locale::phrase(text).into_owned(),
            }],
            href: (!command.is_empty()).then(|| format!("command:{command}")),
            ..Default::default()
        }
    }
}

impl Contents {
    pub fn new(items: Vec<Item>) -> Self {
        let lines = items.iter().flat_map(|item| &item.lines);
        let parts = lines.flat_map(|line| line.nodes.iter().flat_map(|node| &node.parts));
        let glyphs = view::status::glyphs(parts);
        Self {
            items,
            glyphs,
            #[cfg(feature = "smoke")]
            links: Default::default(),
        }
    }

    /// The parts of a view from top to bottom.
    pub fn list<'a>(&'a self, view: &str, own: &'a [Item]) -> Vec<&'a Item> {
        let others = self.items.iter().filter(|item| item.view == view);
        let mut list = own.iter().chain(others).collect::<Vec<_>>();
        list.sort_by(|a, b| {
            let [(first, before), (second, after)] = [a.place(), b.place()];
            first.cmp(second).then(before.total_cmp(&after))
        });
        list
    }
}

impl Line {
    /// The words of a paragraph. Pieces of one word stay on the same row, such
    /// as a link and the full stop after it.
    pub(super) fn words(&self) -> Vec<Vec<Piece<'_>>> {
        let mut words = vec![Vec::new()];
        for (ix, node) in self.nodes.iter().enumerate() {
            for part in &node.parts {
                let StatusPart::Text { text } = part else {
                    words.last_mut().unwrap().push(Piece::Icon(ix, part));
                    continue;
                };
                let mut rest = text.as_str();
                while let Some(next) = rest.chars().next() {
                    // Chinese and Japanese have no spaces to break at.
                    let end = match next {
                        '\u{2e80}'.. => next.len_utf8(),
                        _ => rest
                            .find(|c| c == ' ' || c >= '\u{2e80}')
                            .map_or(rest.len(), |at| {
                                at + usize::from(rest[at..].starts_with(' '))
                            }),
                    };
                    let (word, after) = rest.split_at(end);
                    words.last_mut().unwrap().push(Piece::Text(ix, word));
                    if word.ends_with(' ') || next >= '\u{2e80}' {
                        words.push(Vec::new());
                    }
                    rest = after;
                }
            }
        }
        words.retain(|word| !word.is_empty());
        words
    }
}

impl Workbench {
    pub(super) fn follow_empty_view(&mut self, href: &str, w: &mut Window, cx: &mut Context<Self>) {
        let own = self.follow_guide(href, w, cx);
        let href = own.as_str();
        // Buttons of the workbench also work without extensions.
        if let Some(id) = href.strip_prefix("command:")
            && (self.init_here(id, w, cx) || self.native_command(id, &Value::Null, w, cx))
        {
            return;
        }
        self.send(json!({"type":"welcomeLink","href":href}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(value: Value) -> Item {
        serde_json::from_value(value).unwrap()
    }

    fn texts(list: Vec<&Item>) -> Vec<&str> {
        list.into_iter()
            .map(|item| match &item.lines[0].nodes[0].parts[0] {
                StatusPart::Text { text } => text.as_str(),
                StatusPart::Icon { .. } => unreachable!(),
            })
            .collect()
    }

    fn text(view: &str, text: &str, group: Option<&str>, order: Option<f64>) -> Item {
        item(
            json!({"view": view, "group": group, "order": order, "enabled": true,
            "lines": [{"button": false, "nodes": [{"parts": [{"text": text}]}]}]}),
        )
    }

    #[test]
    fn parts_of_extensions_go_between_the_own_ones() {
        let contents = Contents::new(vec![
            text("tests", "later", None, None),
            text("files", "elsewhere", None, None),
            text("tests", "last", None, Some(11.)),
            text("tests", "first", Some("2_open"), None),
        ]);
        let own = [
            Item::own("", 5., &[("none", "")]),
            Item::own("", 10., &[("more", "extensions")]),
        ];
        assert_eq!(
            texts(contents.list("tests", &own)),
            ["first", "none", "later", "more", "last"]
        );
    }

    #[test]
    fn a_link_keeps_the_full_stop_behind_it() {
        let text = |text: &str| StatusPart::Text { text: text.into() };
        let node = |parts, href: Option<&str>| Node {
            parts,
            href: href.map(Into::into),
            ..Default::default()
        };
        let line = Line {
            button: false,
            nodes: vec![
                node(vec![text("Or ")], None),
                node(vec![text("add one")], Some("command:add")),
                node(vec![text(". 完了a b")], None),
            ],
        };
        use Piece::Text;
        assert_eq!(
            line.words(),
            [
                vec![Text(0, "Or ")],
                vec![Text(1, "add ")],
                vec![Text(1, "one"), Text(2, ". ")],
                vec![Text(2, "完")],
                vec![Text(2, "了")],
                vec![Text(2, "a ")],
                vec![Text(2, "b")],
            ]
        );
    }
}
