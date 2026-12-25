//! The card for a commit. The pointer can go into it, and the text and the
//! commands of extensions come when they are there.
use super::*;
use crate::workbench::{
    blame,
    hovers::rules,
    source_control::cards::{Extra, Facts, Link, Subject, others},
    view::hover_card::Look,
};
use gpui::{AnyElement, AnyView, RenderImage, StyleRefinement, WeakEntity, rems};
use gpui_kit::component::text::{TextView, TextViewState, TextViewStyle};
use std::sync::Arc;

const WIDTH: f32 = 440.;
/// Longer messages scroll.
const TEXT: f32 = 260.;

/// The name of a branch or a tag with its look.
struct Name {
    text: String,
    glyph: Vec<u8>,
    front: u32,
    back: u32,
}

pub(in crate::workbench) struct CommitCard {
    owner: WeakEntity<Workbench>,
    root: PathBuf,
    id: String,
    short: String,
    pub facts: Facts,
    pub extra: Option<Extra>,
    pub face: Option<Arc<RenderImage>>,
    names: Vec<Name>,
    glyphs: [Vec<u8>; 4],
    text: Entity<TextViewState>,
    /// The Markdown in the text.
    pub shown: String,
    /// Where the commands are.
    #[cfg(feature = "smoke")]
    pub places: std::rc::Rc<std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>>,
    _load: Task<()>,
}

impl CommitCard {
    pub fn new(subject: Subject, app: &mut Workbench, cx: &mut Context<Workbench>) -> Entity<Self> {
        let Subject {
            root,
            id,
            facts,
            names,
        } = subject;
        let glyph =
            |name: &str, usual: &'static [u8]| app.product_icons.get(name, usual).to_owned();
        let glyphs = [
            glyph("account", icons::account()),
            glyph("history", icons::HISTORY),
            glyph("git-commit", icons::git_commit()),
            glyph("copy", icons::drawn('\u{ebcc}')),
        ];
        let names = names.into_iter().map(|(name, own)| {
            let (glyph, front, back) = app.name_look(own, name.kind, false, cx);
            Name {
                glyph: glyph.to_owned(),
                text: name.name,
                front,
                back,
            }
        });
        let names = names.collect();
        let facts = app.git_api.cards.facts(&id).cloned().unwrap_or(facts);
        let (extra, face) = app.known_extra(&root, &id);
        let shown = Subject::text(&facts, extra.as_ref());
        let short = app.short_commit(&id).to_owned();
        let owner = cx.weak_entity();
        let card = cx.new(|cx| Self {
            text: cx.new(|cx| TextViewState::markdown(&shown, cx)),
            _load: cx.spawn(async move |card, cx| {
                let _ = Self::load(card, cx).await;
            }),
            owner,
            root,
            id,
            short,
            facts,
            extra,
            face,
            names,
            glyphs,
            shown,
            #[cfg(feature = "smoke")]
            places: Default::default(),
        });
        #[cfg(feature = "smoke")]
        {
            app.git_api.cards.shown = Some(card.downgrade());
        }
        card
    }

    /// First what Git says, then what extensions say, then the picture.
    async fn load(card: WeakEntity<Self>, cx: &mut gpui::AsyncApp) -> anyhow::Result<()> {
        let (owner, root, id, facts) = card.read_with(cx, |card, _| {
            let facts = card.facts.clone();
            (
                card.owner.clone(),
                card.root.clone(),
                card.id.clone(),
                facts,
            )
        })?;
        let mut facts = facts;
        if facts.counts.is_none() {
            let (from, commit) = (root.clone(), id.clone());
            let read = cx.background_spawn(async move { Facts::read(&from, &commit) });
            if let Ok(read) = read.await {
                facts = read;
                owner.update(cx, |app, _| {
                    app.git_api.cards.keep_facts(&id, facts.clone());
                })?;
                card.update(cx, |card, cx| {
                    card.facts = facts.clone();
                    card.sync(cx);
                })?;
            }
        }
        let (extra, avatar) = owner.update(cx, |app, cx| {
            let extra = app.ask_about(&root, &id, &facts, cx);
            (extra, app.ask_for_avatar(&root, &id, &facts, cx))
        })?;
        // The channels close with the answer, which is not in them.
        if let Some(extra) = extra {
            let _ = extra.recv().await;
            Self::learn(&card, cx)?;
        }
        if let Some(avatar) = avatar {
            let _ = avatar.recv().await;
        }
        let picture = owner.update(cx, |app, cx| app.ask_for_picture(&root, &id, cx))?;
        if let Some(picture) = picture {
            let _ = picture.recv().await;
        }
        Self::learn(&card, cx)
    }

    fn learn(card: &WeakEntity<Self>, cx: &mut gpui::AsyncApp) -> anyhow::Result<()> {
        card.update(cx, |card, cx| {
            if let Some(app) = card.owner.upgrade() {
                (card.extra, card.face) = app.read(cx).known_extra(&card.root, &card.id);
                card.sync(cx);
            }
        })
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let shown = Subject::text(&self.facts, self.extra.as_ref());
        if shown != self.shown {
            self.text = cx.new(|cx| TextViewState::markdown(&shown, cx));
            self.shown = shown;
        }
        cx.notify();
    }

    /// Do something in the window after this frame.
    fn act(
        &self,
        cx: &Context<Self>,
        act: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + Clone + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
        let owner = self.owner.clone();
        cx.listener(move |_, _, w, cx| {
            let (owner, act) = (owner.clone(), act.clone());
            w.defer(cx, move |w, cx| {
                let _ = owner.update(cx, |app, cx| {
                    app.hide_card(cx);
                    act(app, w, cx);
                });
            });
        })
    }

    /// A name that starts a mail.
    fn person(
        &self,
        id: (&'static str, usize),
        name: &str,
        email: &str,
        look: Look,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let name = name.to_owned();
        let address = url::Url::parse(&format!("mailto:{email}")).ok();
        let address = address.filter(|_| !email.is_empty()).map(String::from);
        div()
            .id(id)
            .font_weight(gpui::FontWeight::BOLD)
            .when_some(address, |s, address| {
                s.cursor_pointer()
                    .text_color(rgb(look.link))
                    .link(name.clone(), cx)
                    .on_click(self.act(cx, move |app, w, cx| {
                        app.open_page(&address, sites::From::Elsewhere, false, w, cx);
                    }))
            })
            .child(name)
    }

    fn command(
        &self,
        id: impl Into<gpui::ElementId>,
        glyph: Option<&[u8]>,
        text: &str,
        tip: &str,
        look: Look,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .gap(px(4.))
            .cursor_pointer()
            .text_color(rgb(look.link))
            .link(tip.to_owned(), cx)
            .children(glyph.map(|glyph| icon(glyph, 14., look.link)))
            .when(!text.is_empty(), |s| s.child(text.to_owned()))
    }

    fn counts(&self, cx: &gpui::App) -> Option<Div> {
        let [files, added, gone] = self.facts.counts.filter(|counts| counts[0] > 0)?;
        let many = |count: usize, word: &str| {
            format!("{count} {word}{}", if count == 1 { "" } else { "s" })
        };
        let part = |count, word: &str, sign: &str, (key, dark, light): (&str, u32, u32)| {
            let color = theme::tint(cx, &format!("scmGraph.historyItemHover{key}"), dark, light);
            let text = format!("{}({sign})", many(count, word));
            (count > 0).then(|| {
                row()
                    .child(",")
                    .child(div().pl(px(4.)).text_color(rgb(color)).child(text))
            })
        };
        let added = part(
            added,
            "insertion",
            "+",
            ("AdditionsForeground", 0x81b88b, 0x587c0c),
        );
        let gone = part(
            gone,
            "deletion",
            "-",
            ("DeletionsForeground", 0xc74e39, 0xad0707),
        );
        let files = format!("{} changed", many(files, "file"));
        Some(
            row()
                .flex_wrap()
                .child(files)
                .children(added)
                .children(gone),
        )
    }

    fn commands(&self, look: Look, cx: &Context<Self>) -> Div {
        let [.., commit, copy] = &self.glyphs;
        let open = {
            let (root, id) = (self.root.clone(), self.id.clone());
            self.command(
                "card-open",
                Some(commit),
                &self.short,
                "Open Commit",
                look,
                cx,
            )
            .on_click(self.act(cx, move |app, w, cx| {
                app.view_commit(root.clone(), id.clone(), None, w, cx);
            }))
        };
        let copy = {
            let id = self.id.clone();
            self.command("card-copy", Some(copy), "", "Copy Commit Hash", look, cx)
                .on_click(self.act(cx, move |_, _, cx| {
                    let item = gpui::ClipboardItem::new_string(id.clone());
                    crate::workbench::clipboard::put(item, cx);
                }))
        };
        let links = self.extra.iter().flat_map(|extra| &extra.commands);
        let links = links.enumerate().map(|(ix, link): (usize, &Link)| {
            let glyph = link.icon.and_then(icons::codicon);
            let tip = link.tooltip.as_deref().unwrap_or(&link.text);
            let run = link.clone();
            self.command(
                ("card-link", ix),
                glyph.as_deref(),
                &link.text,
                tip,
                look,
                cx,
            )
            .on_click(self.act(cx, move |app, _, _| app.run_card_command(&run)))
            .into_any_element()
        });
        let links: Vec<AnyElement> = links.collect();
        let line = row();
        #[cfg(feature = "smoke")]
        let line = {
            let places = self.places.clone();
            line.on_children_prepainted(move |all, _, _| *places.borrow_mut() = all)
        };
        line.flex_wrap()
            .gap(px(8.))
            .child(open)
            .child(copy)
            .when(!links.is_empty(), |s| s.child("|").children(links))
    }
}

impl Render for CommitCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::new(cx);
        let colors = theme::palette(cx);
        let line = || div().h(px(1.)).w_full().bg(rgb(look.border));
        let [account, history, ..] = &self.glyphs;
        let sign = |glyph: &[u8]| icon(glyph, 16., look.text);
        let face = match &self.face {
            Some(face) => gpui::img(face.clone()).size(px(20.)).into_any_element(),
            None => sign(account).into_any_element(),
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let ago = ages::of_git(
            now.unwrap_or_default().as_secs() as i64,
            self.facts.time,
            true,
        );
        let when = format!("{ago} ({})", blame::local_date(self.facts.time));
        let name = ("card-author", 0);
        let (writer, email) = (&self.facts.author, &self.facts.email);
        let name = self.person(name, writer, email, look, cx);
        let author = row()
            .flex_wrap()
            .gap(px(5.))
            .child(face)
            .child(row().child(name).child(","))
            .child(sign(history))
            .child(div().text_color(rgb(colors.dim)).child(when));
        let others = others(&self.facts).into_iter().enumerate();
        let others = others.map(|(ix, (name, email))| {
            row()
                .gap(px(5.))
                .child(sign(account))
                .child(self.person(("card-author", ix + 1), &name, &email, look, cx))
                .child(div().italic().child("(Co-author)"))
        });
        let owner = self.owner.clone();
        let code = StyleRefinement::default()
            .bg(rgb(look.code))
            .px(px(6.))
            .py(px(4.))
            .border_0()
            .text_size(px(12.));
        let style = TextViewStyle::default().paragraph_gap(rems(0.25));
        let style = style.code_block(code);
        let text = TextView::new(&self.text)
            .style(style)
            .selectable(true)
            .text_color(rgb(look.text))
            .inline_code_style(StyleRefinement::default().bg(rgb(look.code)))
            .code_block_actions(|_, _, _| gpui::Empty)
            .link(|link, _| rules::page(&link.url).map(|url| link.clone().url(url)))
            .link_tooltip(|url, w, cx| Tooltip::new(url.clone()).build(w, cx))
            .on_link_click(move |url, _, w, cx| {
                let (owner, page) = (owner.clone(), rules::page(url));
                w.defer(cx, move |w, cx| {
                    let _ = owner.update(cx, |app, cx| {
                        if let Some(page) = page {
                            app.open_page(&page, sites::From::Elsewhere, false, w, cx);
                        }
                    });
                });
            });
        let names = self.names.iter().map(|name| {
            row()
                .max_w_full()
                .h(px(18.))
                .px(px(5.))
                .gap(px(3.))
                .rounded(px(9.))
                .text_size(px(11.))
                .bg(rgba(name.back))
                .text_color(rgba(name.front))
                .child(icon(&name.glyph, 12., name.front >> 8))
                .child(div().min_w_0().truncate().child(name.text.clone()))
        });
        let names: Vec<_> = names.collect();
        col()
            .id("commit-card")
            .named(Role::Group, "Commit")
            .w(px(WIDTH))
            .py(px(4.))
            .gap(px(5.))
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(rgb(look.text))
            .child(author)
            .children(others)
            .child(
                div()
                    .id("commit-card-text")
                    .max_h(px(TEXT))
                    .overflow_y_scroll()
                    .child(text),
            )
            .children(
                self.counts(cx)
                    .map(|counts| col().gap(px(5.)).child(line()).child(counts)),
            )
            .when(!names.is_empty(), |s| {
                s.child(line())
                    .child(row().flex_wrap().gap(px(4.)).children(names))
            })
            .child(line())
            .child(self.commands(look, cx))
    }
}

impl Workbench {
    /// Show a card while the pointer rests on this.
    pub(in crate::workbench) fn card_above(
        &self,
        line: Stateful<Div>,
        find: impl Fn(&Self) -> Option<Subject> + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let owner = cx.weak_entity();
        line.hoverable_tooltip(move |w, cx| {
            let card = owner.update(cx, |app, cx| Some(CommitCard::new(find(app)?, app, cx)));
            let card = card.ok().flatten();
            let tip: AnyView =
                Tooltip::element(move |_, _| div().occlude().children(card.clone())).build(w, cx);
            tip
        })
        .tooltip_show_delay(tip_delay::delay())
    }
}
