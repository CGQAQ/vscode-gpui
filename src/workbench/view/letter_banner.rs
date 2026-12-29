//! The bar above a document with too many unusual characters for boxes.
use super::*;
use crate::workbench::parts::holds_presses;
use lookalikes::Marks;

const HEIGHT: f32 = 26.;

/// The bar goes with its button, so the keyboard goes back to the text.
fn leave(event: &gpui::ClickEvent, focus: &FocusHandle, w: &mut Window, cx: &mut gpui::App) {
    if matches!(event, gpui::ClickEvent::Keyboard(_)) {
        w.focus(focus, cx);
    }
}

fn bar(
    app: &Workbench,
    (editor, marks): (&Entity<EditorState>, &Entity<Marks>),
    owner: &gpui::WeakEntity<Workbench>,
    [warning, close]: [&[u8]; 2],
    cx: &gpui::App,
) -> Option<impl IntoElement + use<>> {
    let crowd = marks.read(cx).crowd()?;
    let (title, command) = crowd.link();
    let [back, text, info] = colors(cx);
    let (owner, marks) = (owner.clone(), marks.clone());
    let by_key = |part: &str, item| {
        let id = format!("letter-banner-{part}-{}", editor.entity_id());
        app.in_header_as(id, item, cx)
    };
    let link = div()
        .id("letter-banner-link")
        .named(Role::Link, title)
        .flex_shrink_0()
        .pl(px(9.))
        .underline()
        .cursor_pointer()
        .child(title)
        .on_click({
            let focus = editor.focus_handle(cx);
            move |event, w, cx| {
                let _ = owner.update(cx, |app, cx| app.stop_lookalikes(command, cx));
                leave(event, &focus, w, cx);
            }
        });
    let close = tool_button("letter-banner-close", "Close Banner", cx)
        .child(icon(close, 16., text))
        .on_click({
            let focus = editor.focus_handle(cx);
            move |event, w, cx| {
                marks.update(cx, Marks::close);
                leave(event, &focus, w, cx);
            }
        });
    Some(
        holds_presses(row())
            .w_full()
            .h(px(HEIGHT))
            .flex_shrink_0()
            .pl(px(10.))
            .pr(px(6.))
            .gap(px(6.))
            .bg(rgb(back))
            .text_color(rgb(text))
            .text_size(px(12.))
            .child(icon(warning, 16., info))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(gpui::text!(say(crowd.message()))),
            )
            .child(by_key("link", link))
            .child(spacer())
            .child(by_key("close", close)),
    )
}

/// The colors behind a banner, of its text and of its icon.
pub(super) fn colors(cx: &gpui::App) -> [u32; 3] {
    let colors = theme::palette(cx);
    let color = |key, usual| theme::named_color(cx, key, colors.editor).unwrap_or(usual);
    let usual = match cx.global::<theme::Active>().kind.as_str() {
        // The selection is too bright for a bar in light themes.
        "light" => mix_black(colors.active),
        _ => colors.active,
    };
    let info = color("editorInfo.foreground", colors.link);
    [
        color("banner.background", usual),
        color("banner.foreground", colors.active_text),
        color("banner.iconForeground", info),
    ]
}

fn mix_black(color: u32) -> u32 {
    let part = |shift: u32| ((color >> shift & 0xff) * 7 / 10) << shift;
    part(16) | part(8) | part(0)
}

impl Workbench {
    /// An editor with this bar above it, if it needs one.
    pub(super) fn with_letter_banner(
        &self,
        editor: &Entity<EditorState>,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let glyphs = [
            self.product_icons.get("warning", icons::WARNING),
            self.product_icons.get("close", icons::CLOSE),
        ];
        let marks = self.lookalikes.of(editor.entity_id());
        match marks.and_then(|marks| bar(self, (editor, marks), &cx.weak_entity(), glyphs, cx)) {
            None => content,
            Some(bar) => col()
                .size_full()
                // It covers the space in front of the text, too.
                .child(div().flex_shrink_0().ml(px(-10.)).child(bar))
                .child(div().relative().flex_1().min_h_0().child(content)),
        }
    }
}
