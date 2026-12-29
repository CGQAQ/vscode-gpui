//! What a row of the Extensions view says under the pointer.
use super::*;
use crate::workbench::gallery::shelves::Shelf;

const HISTORY: char = '\u{ea82}';
const WARNING: char = '\u{ea6c}';
const ERROR: char = '\u{ea87}';
const INFO: char = '\u{ea74}';
const CHECK: char = '\u{eb77}';
const STAR: char = '\u{eb59}';

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Card {
    pub name: String,
    pub version: String,
    pub pre_release: bool,
    /// Where it is, how many use it and how they like it.
    pub facts: Vec<(Option<char>, String)>,
    pub about: String,
    pub publisher: String,
    pub verified: bool,
    pub latest: Option<String>,
    /// What it did and whether something is wrong.
    pub notes: Vec<(char, String)>,
}

/// Like VS Code: whole numbers with their digits in groups.
fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn plural(count: u64, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{} {one}s", grouped(count)),
    }
}

impl Workbench {
    pub(in crate::workbench) fn extension_card(&self, shelf: Shelf, id: &str) -> Card {
        let local = self.local_info(id).filter(|_| !shelf.remote());
        let listing = self.listing(id).filter(|_| local.is_none());
        let publisher = id.split_once('.').map_or(id, |parts| parts.0);
        let mut card = Card {
            name: id.to_owned(),
            publisher: publisher.to_owned(),
            ..Default::default()
        };
        if let Some(ext) = local {
            card.name.clone_from(&ext.name);
            card.version.clone_from(&ext.version);
            card.about.clone_from(&ext.description);
            card.pre_release = ext.version.contains('-') || self.gallery.channels.previews(id);
        }
        if let Some(item) = listing {
            card.name.clone_from(&item.display_name);
            card.version.clone_from(&item.version);
            card.about.clone_from(&item.description);
            card.pre_release = item.pre_release;
            card.verified = item.verified;
            let count = plural(item.downloads, "download");
            card.facts.push((None, count));
            if let Some(rating) = item.rating.filter(|_| item.reviews > 0) {
                let text = format!("{rating:.1} ({})", plural(item.reviews, "rating"));
                card.facts.push((Some(STAR), text));
            }
        }
        if self.is_builtin(id) {
            card.facts.push((None, say("Built-in").to_owned()));
        } else if self.is_installed(id) {
            let scope = self.extension_scope(id);
            card.facts.push((None, format!("Installed for {scope}")));
        } else if self.far_version(id).is_some() {
            let place = self.far_place();
            card.facts.push((None, format!("Installed on {place}")));
        } else if self.is_loaded(id) {
            card.facts
                .push((None, "Loaded for this session".to_owned()));
        }
        card.latest = self.newer_version(id);
        let runtime = self.extension_runtime.get(&id.to_ascii_lowercase());
        if let Some(runtime) = runtime.filter(|_| local.is_some()) {
            if let Some(ms) = runtime.total {
                let start = matches!(runtime.event.as_deref(), Some("*" | "onStartupFinished"));
                let when = if start { " (Startup)" } else { "" };
                card.notes
                    .push((HISTORY, format!("Activation time: {ms}ms{when}")));
            } else if runtime.status != "Active" {
                let mark = if runtime.status == "Activating" {
                    HISTORY
                } else {
                    ERROR
                };
                card.notes.push((mark, runtime.status.clone()));
            }
            if runtime.errors > 0 {
                let text = plural(runtime.errors, "uncaught error");
                card.notes.push((ERROR, text));
            }
        }
        if let Some(text) = self.update_time(id) {
            card.notes.push((INFO, text));
        }
        if self.is_deprecated(id) {
            let text = "Open VSX says that nobody maintains it any more.";
            card.notes.push((WARNING, text.to_owned()));
        }
        let limits = self.restricted_limits(id);
        let limits = limits.filter(|_| !self.explicitly_disabled(id));
        let about = limits.map(|limits| limits.about());
        if let Some(reason) = about.or_else(|| self.disabled_reason(id)) {
            card.notes.push((INFO, reason));
        }
        card.notes
            .extend(self.recommended_because(id).map(|why| (STAR, why)));
        card
    }

    pub(super) fn show_card(
        card: Card,
    ) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
        move |w, cx| {
            let card = card.clone();
            Tooltip::element(move |_, cx| draw(&card, theme::palette(cx))).build(w, cx)
        }
    }
}

fn mark(glyph: char, colors: theme::Palette) -> Option<gpui::Svg> {
    icons::codicon(glyph).map(|svg| icon(&svg, 14., colors.dim))
}

fn draw(card: &Card, colors: theme::Palette) -> Div {
    let small = || {
        row()
            .gap(px(6.))
            .flex_wrap()
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
    };
    let line = || div().h(px(1.)).w_full().my(px(3.)).bg(rgb(colors.border));
    let has_facts = !card.facts.is_empty();
    col()
        .w(px(340.))
        .py(px(3.))
        .gap(px(4.))
        .text_size(px(13.))
        .child(
            row()
                .gap(px(6.))
                .flex_wrap()
                .child(div().font_weight(FontWeight::BOLD).child(card.name.clone()))
                .when(!card.version.is_empty(), |s| {
                    let version = format!("v{}", card.version);
                    s.child(div().text_color(rgb(colors.dim)).child(version))
                })
                .when(card.pre_release, |s| {
                    s.child(
                        label(say("Pre-Release"))
                            .px(px(4.))
                            .rounded(px(3.))
                            .badged(colors),
                    )
                }),
        )
        .when(has_facts, |s| {
            let facts = card.facts.iter().map(|(glyph, text)| {
                row()
                    .gap(px(3.))
                    .children(glyph.and_then(|glyph| mark(glyph, colors)))
                    .child(text.clone())
            });
            s.child(small().gap(px(12.)).children(facts))
        })
        .when(!card.about.is_empty(), |s| {
            s.child(div().line_clamp(6).child(card.about.clone()))
        })
        .child(
            small()
                .child(card.publisher.clone())
                .when(card.verified, |s| {
                    s.child(
                        row()
                            .gap(px(3.))
                            .children(mark(CHECK, colors))
                            .child("Verified on Open VSX"),
                    )
                }),
        )
        .when_some(card.latest.as_ref(), |s, latest| {
            s.child(small().child(format!("Latest version: {latest}")))
        })
        .when(!card.notes.is_empty(), |s| {
            s.child(line())
                .children(card.notes.iter().map(|(glyph, text)| {
                    row()
                        .gap(px(6.))
                        .items_start()
                        .text_size(px(12.))
                        .children(mark(*glyph, colors))
                        .child(div().flex_1().min_w_0().child(text.clone()))
                }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_easy_to_read() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(12_345_678), "12,345,678");
        assert_eq!(plural(1, "rating"), "1 rating");
        assert_eq!(plural(1200, "download"), "1,200 downloads");
    }
}
