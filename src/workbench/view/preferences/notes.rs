//! The words beside the name of a setting: whether it is new, where else it is
//! changed, and who changed its default.
use super::*;
use gpui::{AnyElement, AnyView, WeakEntity};
use settings::places::{Notes, Place, Visit};

const PREVIEW: &str = "Preview setting: this setting controls a new feature that is still under refinement yet ready to use. Feedback is welcome.";
const EXPERIMENTAL: &str = "Experimental setting: this setting controls a new feature that is actively being developed and may be unstable. It is subject to change or removal.";
const ADVANCED: &str = "Advanced setting: this setting is intended for advanced scenarios and configurations. Only modify this if you know what it does.";
const UNTRUSTED: &str = "The setting value can only be applied in a trusted workspace.";
const SHARED: &str = "The setting is not specific to the current profile, and will retain its value when switching profiles.";

fn tip(s: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    s.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
}

/// A word that is in the note, with its explanation.
fn note(name: &'static str, index: usize, text: &'static str) -> Stateful<Div> {
    div()
        .id((name, index))
        .named(Role::Note, text)
        .flex_none()
        .child(say(text))
}

/// The list behind "Modified elsewhere". It stays while the mouse is on it.
struct Elsewhere {
    owner: WeakEntity<Workbench>,
    key: String,
    here: bool,
    places: Vec<Place>,
    languages: Vec<Place>,
}

impl Render for Elsewhere {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let start = match self.here {
            true => say("The setting has also been modified in the following scopes:"),
            false => say("The setting has been modified in the following scopes:"),
        };
        let parts = [
            (start, &self.places),
            (
                say("The following languages have default overrides:"),
                &self.languages,
            ),
        ];
        let mut list = col()
            .id("setting-places")
            .occlude()
            .max_w(px(420.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .gap(px(3.));
        for (part, (start, places)) in parts.into_iter().enumerate() {
            if places.is_empty() {
                continue;
            }
            list = list.child(
                div()
                    .when(part > 0 && !self.places.is_empty(), |s| s.mt(px(6.)))
                    .child(say(start)),
            );
            for (i, place) in places.iter().enumerate() {
                let label = place.label();
                let visit = Visit(self.key.clone(), place.clone());
                let owner = self.owner.clone();
                list = list.child(
                    row().gap(px(6.)).pl(px(6.)).child("•").child(
                        div()
                            .id((["setting-place", "setting-default"][part], i))
                            .link(label.clone(), cx)
                            .cursor_pointer()
                            .text_color(rgb(p.link))
                            .child(label)
                            .on_click(move |_, w, cx| {
                                let _ =
                                    owner.update(cx, |app, cx| app.visit_setting(&visit, w, cx));
                            }),
                    ),
                );
            }
        }
        list
    }
}

/// Where else the setting is changed. One place can be named here.
fn elsewhere(
    notes: &Notes,
    start: &'static str,
    key: &str,
    index: usize,
    cx: &mut Context<Workbench>,
) -> AnyElement {
    let p = theme::palette(cx);
    if let Some(place) = notes.only() {
        let label = place.label();
        let visit = Visit(key.into(), place.clone());
        return row()
            .flex_none()
            .gap(px(4.))
            .child(say(start))
            .child(
                div()
                    .id(("setting-place", index))
                    .link(label.clone(), cx)
                    .cursor_pointer()
                    .text_color(rgb(p.link))
                    .child(label)
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.visit_setting(&visit, w, cx);
                    })),
            )
            .into_any_element();
    }
    let owner = cx.weak_entity();
    let (key, here) = (key.to_owned(), notes.here);
    let (places, languages) = (notes.places.clone(), notes.languages.clone());
    note("setting-elsewhere", index, start)
        .hoverable_tooltip(move |w, cx| {
            let list = cx.new(|_| Elsewhere {
                owner: owner.clone(),
                key: key.clone(),
                here,
                places: places.clone(),
                languages: languages.clone(),
            });
            let tip: AnyView = Tooltip::element(move |_, _| list.clone()).build(w, cx);
            tip
        })
        .tooltip_show_delay(tip_delay::delay())
        .into_any_element()
}

pub(super) fn render(
    app: &Workbench,
    notes: &Notes,
    key: &str,
    index: usize,
    cx: &mut Context<Workbench>,
) -> Option<Div> {
    let p = theme::palette(cx);
    let (back, text) = (p.count, p.count_text);
    let stage = notes.stage.map(|stage| match stage {
        "Preview" => ("setting-preview", stage, PREVIEW),
        _ => ("setting-experimental", stage, EXPERIMENTAL),
    });
    let expert = notes
        .advanced
        .then_some(("setting-advanced", "Advanced", ADVANCED));
    let badges: Vec<_> = stage
        .into_iter()
        .chain(expert)
        .map(|(id, name, about)| {
            tip(note(id, index, name), say(about).to_owned())
                .px(px(4.))
                .rounded(px(4.))
                .bg(rgb(back))
                .text_color(rgb(text))
        })
        .collect();

    let mut parts: Vec<AnyElement> = vec![];
    if notes.untrusted {
        let shield = app.product_icons.get("shield", icons::drawn('\u{eb53}'));
        let name = "Requires workspace trust";
        let line = div()
            .id(("setting-trust", index))
            .link(name, cx)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
            .cursor_pointer()
            .child(icon(shield, 12., p.dim))
            .child(say(name))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                app.command(&Cmd(trust::MANAGE), w, cx);
            }));
        parts.push(tip(line, say(UNTRUSTED).to_owned()).into_any_element());
    }
    if notes.shared && !notes.managed {
        let line = note("setting-shared", index, say("Applies to all profiles"));
        parts.push(tip(line, say(SHARED).to_owned()).into_any_element());
    } else if let Some(start) = notes.elsewhere() {
        parts.push(elsewhere(notes, start, key, index, cx));
    }
    if let Some(source) = notes.source() {
        let line = note("setting-source", index, say("Default value changed"));
        parts.push(tip(line, source).into_any_element());
    }
    if badges.is_empty() && parts.is_empty() {
        return None;
    }
    let mut line = row()
        .flex_none()
        .max_w_full()
        .overflow_hidden()
        .text_size(px(11.))
        .italic()
        .text_color(rgb(p.dim))
        .children(badges.into_iter().map(|badge| badge.mr(px(5.))));
    if !parts.is_empty() {
        line = line.child("(");
        for (i, part) in parts.into_iter().enumerate() {
            line = line.children((i > 0).then_some(" • ")).child(part);
        }
        line = line.child(")");
    }
    Some(line)
}
