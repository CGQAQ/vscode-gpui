use super::*;
use host::debug::ExceptionInfo;

enum Style {
    Title,
    Body,
    Detail,
    Trace,
    Warning,
}

struct Line {
    style: Style,
    depth: u8,
    text: String,
}

// Display and copy the same plain text. In particular, an evaluateName or a
// path in an adapter's stack trace is never interpreted as a command.
fn lines(info: &ExceptionInfo) -> Vec<Line> {
    let mut result = Vec::new();
    let mut add = |style, depth, text| result.push(Line { style, depth, text });
    if let Some(id) = &info.exception_id {
        add(Style::Title, 0, id.clone());
    }
    if let Some(mode) = &info.break_mode {
        let label = match mode.as_str() {
            "always" => "Always",
            "never" => "Never",
            "unhandled" => "Unhandled",
            "userUnhandled" => "Unhandled in user code",
            other => other,
        };
        add(Style::Detail, 0, format!("Break mode · {label}"));
    }
    if let Some(description) = &info.description {
        add(Style::Body, 0, description.clone());
    }
    for detail in &info.details {
        let depth = detail.depth;
        let name = detail.full_type_name.as_ref().or(detail.type_name.as_ref());
        if depth > 0 {
            add(
                Style::Title,
                depth,
                name.map_or_else(
                    || "Inner exception".into(),
                    |name| format!("Caused by {name}"),
                ),
            );
        } else if let Some(name) = name
            && Some(name) != info.exception_id.as_ref()
        {
            add(Style::Title, depth, name.clone());
        }
        if let Some(message) = &detail.message
            && (depth > 0 || info.description.as_ref() != Some(message))
        {
            add(Style::Body, depth, message.clone());
        }
        if let Some(expression) = &detail.evaluate_name {
            add(Style::Detail, depth, format!("Expression · {expression}"));
        }
        if let Some(trace) = &detail.stack_trace {
            add(Style::Trace, depth, trace.clone());
        }
    }
    if let Some(message) = &info.error {
        add(
            Style::Warning,
            0,
            format!("Exception details unavailable · {message}"),
        );
    }
    if info.truncated {
        add(Style::Detail, 0, "Exception details truncated".into());
    }
    if result.is_empty() {
        result.push(Line {
            style: Style::Body,
            depth: 0,
            text: "Paused on exception".into(),
        });
    }
    result
}

pub(super) fn section_view(
    app: &Workbench,
    info: &ExceptionInfo,
    collapsed: bool,
    cx: &mut Context<Workbench>,
) -> Div {
    let colors = theme::palette(cx);
    let mono = fonts::mono(cx);
    let [red, yellow] = ["errorForeground", "editorWarning.foreground"]
        .map(|name| theme::named(cx, name, colors.sidebar));
    let lines = lines(info);
    let copy = lines
        .iter()
        .map(|line| {
            let indent = "  ".repeat(line.depth.into());
            format!("{indent}{}", line.text)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let header = (app.debug_section(4, "Exception", collapsed, cx))
        .child(spacer())
        .pr(px(6.))
        .child(
            tool_button("debug-copy-exception", "Copy Exception Details", cx)
                .w(px(38.))
                .h(px(19.))
                .child(say("Copy"))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    crate::workbench::clipboard::put(
                        gpui::ClipboardItem::new_string(copy.clone()),
                        cx,
                    );
                })
                .by_key(app, cx),
        );
    col()
        .flex_shrink_0()
        .w_full()
        .child(header)
        .when(!collapsed, |column| {
            column.child(
                col()
                    .id("debug-exception-details")
                    .w_full()
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .px(px(14.))
                    .py(px(5.))
                    .gap(px(3.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .children(lines.into_iter().map(move |line| {
                        let row = div()
                            .flex_shrink_0()
                            .w_full()
                            .pl(px(9. * f32::from(line.depth)));
                        let row = match line.style {
                            Style::Title => {
                                row.font_weight(FontWeight::SEMIBOLD).text_color(rgb(red))
                            }
                            Style::Body => row,
                            Style::Detail => row.text_color(rgb(colors.dim)),
                            Style::Trace => row.font_family(mono.clone()).text_size(px(11.)),
                            Style::Warning => row.text_color(rgb(yellow)),
                        };
                        row.child(line.text)
                    })),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exception_display_preserves_nested_details_and_avoids_repeated_messages() {
        let info: ExceptionInfo = serde_json::from_value(json!({
            "exceptionId":"Error", "description":"Failed", "breakMode":"userUnhandled",
            "details":[{"depth":0, "typeName":"Error", "message":"Failed"},
                {"depth":1, "typeName":"Cause", "message":"Missing", "stackTrace":"one\ntwo"}],
            "truncated":true
        }))
        .unwrap();
        let parts = lines(&info);
        assert_eq!(
            parts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(),
            [
                "Error",
                "Break mode · Unhandled in user code",
                "Failed",
                "Caused by Cause",
                "Missing",
                "one\ntwo",
                "Exception details truncated"
            ]
        );
        assert_eq!(parts[5].depth, 1);
        assert!(matches!(parts[5].style, Style::Trace));
    }
}
