//! The scrolling settings that take a number.
use super::*;
use fonts::Row;

fn rows() -> Vec<Row> {
    let speed = Some((-100., 100.));
    let fast = Some((0., 100.));
    let size = Some((0., 1000.));
    vec![
        (
            "editor.cursorSurroundingLines",
            "Editor · Cursor Surrounding Lines",
            "Lines to keep visible above and below the cursor. Headers from Sticky Scroll count too.",
            json!(0),
            size,
        ),
        (
            "editor.mouseWheelScrollSensitivity",
            "Editor · Mouse Wheel Scroll Sensitivity",
            "How fast editors scroll. A negative number reverses the direction.",
            json!(1),
            speed,
        ),
        (
            "editor.fastScrollSensitivity",
            "Editor · Fast Scroll Sensitivity",
            "How much faster editors scroll while you hold Alt.",
            json!(5),
            fast,
        ),
        (
            "editor.padding.top",
            "Editor · Padding Top",
            "Space above the text in pixels.",
            json!(0),
            size,
        ),
        (
            "editor.padding.bottom",
            "Editor · Padding Bottom",
            "Space below the last line in pixels, if the editor cannot scroll beyond it.",
            json!(0),
            size,
        ),
        (
            "editor.scrollbar.verticalScrollbarSize",
            "Editor · Vertical Scrollbar Size",
            "Width of the vertical scroll bar in pixels.",
            json!(14),
            size,
        ),
        (
            "editor.scrollbar.horizontalScrollbarSize",
            "Editor · Horizontal Scrollbar Size",
            "Height of the horizontal scroll bar in pixels.",
            json!(12),
            size,
        ),
        (
            "workbench.list.mouseWheelScrollSensitivity",
            "Workbench · List Mouse Wheel Scroll Sensitivity",
            "How fast lists and trees scroll. A negative number reverses the direction.",
            json!(1),
            speed,
        ),
        (
            "workbench.list.fastScrollSensitivity",
            "Workbench · List Fast Scroll Sensitivity",
            "How much faster lists and trees scroll while you hold Alt.",
            json!(5),
            fast,
        ),
        (
            "terminal.integrated.mouseWheelScrollSensitivity",
            "Terminal · Mouse Wheel Scroll Sensitivity",
            "How fast terminals scroll. A negative number reverses the direction.",
            json!(1),
            speed,
        ),
        (
            "terminal.integrated.fastScrollSensitivity",
            "Terminal · Fast Scroll Sensitivity",
            "How much faster terminals scroll while you hold Alt.",
            json!(5),
            fast,
        ),
    ]
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = host::Preference> {
    fonts::typed(rows())
}
