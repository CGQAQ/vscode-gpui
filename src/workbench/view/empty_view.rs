//! Draws the texts, links and buttons of a view without content.
use super::*;
use crate::workbench::empty_view::{Item, Line, Look, Node, Piece};
use host::StatusPart;

#[cfg(feature = "smoke")]
pub(super) fn node_text(node: &Node) -> String {
    node.text()
}

pub(super) fn node_words(node: &Node) -> String {
    roles::words([node.text()])
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Press {
    Main,
    /// It follows another one.
    Second,
    Off,
}

impl Press {
    pub fn when(enabled: bool) -> Self {
        if enabled { Self::Main } else { Self::Off }
    }
}

impl Workbench {
    /// None if there is nothing to say about the view.
    pub(super) fn empty_view(
        &self,
        view: &str,
        own: &[Item],
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let list = self.empty_views.list(view, own);
        if list.is_empty() {
            return None;
        }
        let links = &self.parts.links;
        let scroll = links.scroll(view);
        let mut body = col()
            .id(SharedString::from(format!("empty-view-{view}")))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .px(px(14.))
            .py(px(8.))
            .gap(px(10.))
            .text_size(px(12.));
        let mut index = 0;
        for item in list {
            for line in &item.lines {
                let line = match line.nodes.as_slice() {
                    [node] if line.button => (self)
                        .empty_view_button(
                            view,
                            index,
                            node,
                            &self.empty_views.glyphs,
                            Press::when(item.enabled),
                            cx,
                        )
                        .into_any_element(),
                    _ => {
                        let glyphs = &self.empty_views.glyphs;
                        self.empty_view_text(view, index, line, item.enabled, glyphs, cx)
                            .into_any_element()
                    }
                };
                body = body.child(line);
                if links.enters(&format!("empty-view-{view}-{index}")) {
                    scroll.scroll_to_item(index);
                }
                index += 1;
            }
        }
        Some(body)
    }

    /// What gets the keyboard first in an empty view.
    pub(in crate::workbench) fn first_link(
        &self,
        view: &str,
        own: &[Item],
        cx: &gpui::App,
    ) -> Option<FocusHandle> {
        let list = self.empty_views.list(view, own).into_iter();
        let lines = list.flat_map(|item| item.lines.iter().map(|line| (line, item.enabled)));
        let id = lines.enumerate().find_map(|(index, (line, enabled))| {
            let opens = |node: &Node| {
                let href = node.href.as_deref();
                href.is_some_and(|href| enabled || !href.starts_with("command:"))
            };
            let at = line.nodes.iter().position(opens)?;
            Some(match line.button {
                true => format!("empty-view-{view}-{index}"),
                false => format!("empty-view-{view}-{index}-{at}"),
            })
        })?;
        Some(self.parts.links.focus(id.into(), cx))
    }

    pub(super) fn empty_view_button(
        &self,
        view: &str,
        index: usize,
        node: &Node,
        glyphs: &BTreeMap<char, Vec<u8>>,
        press: Press,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let (back, text, hover) = match press {
            Press::Second => {
                let usual = |key, usual| theme::color(cx, key, colors.sidebar, usual);
                let back = usual("button.secondaryBackground", colors.hover);
                let hover = usual("button.secondaryHoverBackground", back);
                (
                    back,
                    usual("button.secondaryForeground", colors.text),
                    hover,
                )
            }
            _ => (colors.button, colors.button_text, colors.button_hover),
        };
        let button = row()
            .id(("empty-view-button", index))
            .w_full()
            .max_w(px(300.))
            .h(px(26.))
            .px(px(10.))
            .gap(px(5.))
            .justify_center()
            .filled(colors)
            .bg(rgb(back))
            .text_color(rgb(text))
            .rounded(px(2.));
        let button = self.status_label(button, &node.parts, glyphs, text);
        let button = button.named(Role::Button, node_words(node));
        let button = self.empty_view_link(button, node, press != Press::Off, cx);
        // A wide side bar keeps the button in the middle.
        row().flex_shrink_0().justify_center().child(match press {
            Press::Main | Press::Second => {
                let button = button.hover(|s| s.bg(rgb(hover)));
                self.reachable(format!("empty-view-{view}-{index}"), button, cx)
            }
            Press::Off => button.opacity(0.4),
        })
    }

    pub(super) fn empty_view_text(
        &self,
        view: &str,
        index: usize,
        line: &Line,
        enabled: bool,
        glyphs: &BTreeMap<char, Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let words = roles::words([line.text()]);
        let mut text = row()
            .id(SharedString::from(format!("{view}-text-{index}")))
            .named(Role::Paragraph, words)
            .flex_shrink_0()
            .flex_wrap();
        // Tab stops once at a link, however many words it has.
        let mut linked = None;
        for (at, word) in line.words().iter().enumerate() {
            let mut pieces = row().max_w_full();
            for (part, piece) in word.iter().enumerate() {
                let (Piece::Text(ix, _) | Piece::Icon(ix, _)) = piece;
                let node = &line.nodes[*ix];
                // `enablement` is about commands. Web pages always open.
                let link = node.href.as_deref();
                let enabled = enabled || link.is_some_and(|href| !href.starts_with("command:"));
                let color = if link.is_some() && enabled {
                    colors.link
                } else {
                    colors.text
                };
                let id = SharedString::from(format!("empty-view-{index}-{at}-{part}"));
                let piece = match piece {
                    // Spaces at the end of a text have no width.
                    Piece::Text(_, text) => div()
                        .id(id)
                        .min_w_0()
                        .text_color(rgb(color))
                        .map(|s| match node.look {
                            Some(Look::Bold) => s.font_weight(FontWeight::BOLD),
                            Some(Look::Italic) => s.italic(),
                            Some(Look::Code) => s.font_family(fonts::mono(cx)),
                            None => s,
                        })
                        .child(text.replace(' ', "\u{a0}")),
                    Piece::Icon(_, icon) => self.status_label(
                        div().id(id),
                        std::slice::from_ref::<StatusPart>(icon),
                        glyphs,
                        color,
                    ),
                };
                let piece = match link {
                    Some(_) => self.empty_view_link(piece, node, enabled, cx),
                    None => piece,
                };
                let piece = piece.when(link.is_some() && enabled, |piece| {
                    let id = SharedString::from(format!("empty-view-{view}-{index}-{ix}"));
                    let piece = match linked.replace(*ix) == Some(*ix) {
                        true => piece,
                        // It has the name of the whole link.
                        false => (piece.named(Role::Link, node_words(node)))
                            .track_focus(&self.parts.links.focus(id.clone(), cx)),
                    };
                    piece.link_line(cx).when(self.reached(&id), |s| {
                        s.underline().bg(rgb(colors.selected))
                    })
                });
                pieces = pieces.child(piece);
            }
            text = text.child(pieces);
        }
        text
    }

    pub(super) fn empty_view_link(
        &self,
        element: Stateful<Div>,
        node: &Node,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let href = node.href.clone().filter(|_| enabled);
        #[cfg(feature = "smoke")]
        let element = element.when_some(href.clone(), |s, href| {
            let links = self.empty_views.links.clone();
            let measure = move |bounds, _: &mut Window, _: &mut gpui::App| {
                links.borrow_mut().entry(href).or_insert(bounds);
            };
            let measure = gpui::canvas(measure, |_, _, _, _| {});
            s.relative().child(measure.absolute().inset_0())
        });
        element
            .when_some(node.title.clone(), |s, title| {
                s.tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .when_some(href, |s, href| {
                s.cursor_pointer()
                    .on_click(cx.listener(move |app, _, w, cx| app.follow_empty_view(&href, w, cx)))
            })
    }
}
