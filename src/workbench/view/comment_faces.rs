//! Pictures in discussions: the faces of authors, and those of reactions.
use super::{comment_threads_view::Target, *};
use crate::workbench::{
    comment_threads::Action,
    hovers::art,
    locale::{phrase, say},
};
use gpui::{AnyElement, App, ObjectFit, img};
use host::review_comments::{Comment, Picture, Reaction};

/// Between the lines, and in a window over the text.
const FACES: [f32; 2] = [28., 20.];
const REACTION: f32 = 14.;

impl Workbench {
    /// Where a picture is, once it is here.
    fn comment_picture(&self, picture: &Picture) -> Option<SharedString> {
        match picture {
            Picture::Path(path) => Some(path.clone().into()),
            Picture::Loaded(id) => self.comments.pictures.get(id).cloned(),
        }
    }

    /// The face of an author. Only a window has a sign for a missing one.
    pub(super) fn comment_face(
        &self,
        face: Option<&Picture>,
        floats: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        let size = px(FACES[usize::from(floats)]);
        let color = theme::palette(cx).dim;
        let glyph = (self.product_icons).get("review-comment-avatar", icons::account());
        let glyph = glyph.to_vec();
        let sign = move || {
            let sign = floats.then(|| icon(&glyph, 16., color));
            let sign = row().size(size).justify_center().children(sign);
            sign.into_any_element()
        };
        let place = div().flex_shrink_0().mr(px(6.));
        let Some(source) = face.and_then(|face| self.comment_picture(face)) else {
            return floats.then(|| place.mt(px(1.)).child(sign()).into_any_element());
        };
        let round = if floats { size / 2. } else { px(3.) };
        let picture = img(art::stored(Some(source)))
            .size(size)
            .rounded(round)
            .object_fit(ObjectFit::Cover)
            .with_fallback(sign);
        let top = px(if floats { 1. } else { 4. });
        Some(place.mt(top).child(picture).into_any_element())
    }

    /// The reactions that somebody chose, and a button for the others.
    pub(super) fn comment_reactions(
        &self,
        note: Target,
        comment: &Comment,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let picking = self.comments.picking == Some((note.key, comment.id));
        let all = comment.reactions.iter().enumerate();
        let more = comment.reactions.iter().any(|r| r.count == 0 && r.enabled);
        let shown: Vec<_> = all
            .filter(|(_, r)| r.count > 0 || picking && r.enabled)
            .map(|(i, r)| self.comment_reaction(note, i, r, cx))
            .collect();
        if shown.is_empty() && !more {
            return None;
        }
        let colors = theme::palette(cx);
        let glyph = icons::codicon('\u{eb35}').unwrap_or_default();
        let pick = more.then(|| {
            note.plain_button(say("Pick Reactions..."), Action::Reactions, true, false, cx)
                .aria_expanded(picking)
                .px(px(3.))
                .child(icon(
                    self.product_icons.get("reactions", &glyph),
                    16.,
                    colors.dim,
                ))
                .tooltip(|w, cx| Tooltip::new(say("Pick Reactions...")).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
        });
        Some(
            (row().flex_wrap().gap(px(3.)).pt(px(2.)))
                .children(shown)
                .children(pick),
        )
    }

    fn comment_reaction(
        &self,
        note: Target,
        index: usize,
        reaction: &Reaction,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Reaction {
            label,
            count,
            active,
            enabled,
            ..
        } = reaction;
        let count = (*count > 0).then(|| count.to_string());
        let name = roles::words([&**label]);
        let name = count
            .iter()
            .fold(name, |name, count| format!("{name} {count}"));
        let tip = SharedString::from(phrase(&reaction.tip()).into_owned());
        let source = reaction.picture.as_ref();
        let source = source.and_then(|picture| self.comment_picture(picture));
        let text = label.clone();
        let words = move || div().truncate().child(text.clone());
        let look = match source {
            Some(source) => img(art::stored(Some(source)))
                .size(px(REACTION))
                .flex_shrink_0()
                .object_fit(ObjectFit::Contain)
                .with_fallback(move || words().into_any_element())
                .into_any_element(),
            None => words().into_any_element(),
        };
        note.plain_button(&name, Action::Reaction(index), *enabled, *active, cx)
            .aria_toggled((*active).into())
            .gap(px(4.))
            .child(look)
            .children(count)
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
    }
}
