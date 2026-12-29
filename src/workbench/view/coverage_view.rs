//! Test coverage: the list of files and functions, the bars in it and in
//! Explorer, and the toolbar and the line numbers of a covered file.
use super::*;
use crate::workbench::coverage::{
    Grade, Kind, Limits, Method, Part, Place, Row, Sums, part, percent, tint,
};
use fonts::Letters;
use gpui::{Bounds, ContentMask, canvas, fill, pattern_slash, point, rgba, size};
use host::testing::CoverageCount;
use list_commands::List;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const COVERED: char = '\u{eab2}';
const UNSET: char = '\u{eabc}';
const SORT: char = '\u{eb55}';
const COLLAPSE: char = '\u{eac5}';
const UP: char = '\u{eaa1}';
const DOWN: char = '\u{ea9a}';
const RERUN: char = '\u{eb37}';
const REPORT: char = '\u{ec2e}';
/// Runs the same tests once more.
const AGAIN: &str = "testing.reRunLastRun";

static MARKS: LazyLock<BTreeMap<char, Vec<u8>>> = LazyLock::new(|| {
    [COVERED, UNSET, SORT, COLLAPSE, UP, DOWN, RERUN, REPORT]
        .into_iter()
        .filter_map(|ch| Some((ch, icons::codicon(ch)?)))
        .collect()
});

fn mark(ch: char) -> &'static [u8] {
    MARKS.get(&ch).map_or(icons::FILE, |glyph| glyph)
}

/// Full only if everything ran, and faint if there was nothing to run.
fn bar(count: CoverageCount, color: u32) -> Div {
    fill_bar(part(count), color).when(count.total == 0, |s| s.opacity(0.5))
}

fn fill_bar(value: f64, color: u32) -> Div {
    let inside = (value * 14.).floor() as f32;
    div()
        .w(px(16.))
        .h(px(8.))
        .flex_shrink_0()
        .border_1()
        .border_color(rgb(color))
        .rounded(px(2.))
        .overflow_hidden()
        .child(div().h_full().w(px(inside)).bg(rgba(color << 8 | 0xb3)))
}

impl Workbench {
    fn grade_color(&self, value: f64, cx: &gpui::App) -> u32 {
        let limits = Limits::read(
            &self
                .settings
                .whole(None, "testing.coverageBarThresholds", ""),
        );
        let (chart, base, dark, light) = match limits.grade(value) {
            Grade::Red => ("charts.red", "editorError.foreground", 0xf14c4c, 0xe51400),
            Grade::Yellow => (
                "charts.yellow",
                "editorWarning.foreground",
                0xcca700,
                0xbf8803,
            ),
            Grade::Green => ("charts.green", "", 0x89d185, 0x388a34),
        };
        let usual = theme::tint(cx, base, dark, light);
        theme::tint(cx, chart, usual, usual)
    }

    fn shown_coverage(&self, sums: &Sums) -> f64 {
        sums.shown(Method::read(
            self.settings.get("testing.displayedCoveragePercent", ""),
        ))
    }

    fn kinds_of_coverage(&self, sums: &Sums, cx: &gpui::App) -> Div {
        let counts = [Some(sums.statements), sums.functions, sums.branches];
        row()
            .gap(px(4.))
            .flex_shrink_0()
            .children(counts.into_iter().flatten().map(|count| {
                let color = match count.total {
                    0 => theme::palette(cx).text,
                    _ => self.grade_color(part(count), cx),
                };
                bar(count, color)
            }))
    }

    /// How much of a file or folder ran, for its row in Explorer.
    pub(in crate::workbench) fn coverage_badge(
        &self,
        path: &Path,
        cx: &gpui::App,
    ) -> Option<Stateful<Div>> {
        if self.settings.get("testing.showCoverageInExplorer", "") == false {
            return None;
        }
        let sums = self.coverage.tree.sums(path)?;
        let value = self.shown_coverage(sums);
        let tip = sums.lines().join("\n");
        Some(
            row()
                .id("coverage-badge")
                .gap(px(4.))
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(rgb(theme::palette(cx).sidebar_text))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .child(percent(value, 0))
                .child(fill_bar(value, self.grade_color(value, cx))),
        )
    }

    pub(super) fn coverage_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let closed = self.coverage.closed;
        let depths = (self.coverage.tree.rows.iter())
            .map(|row| row.depth)
            .collect();
        let arrow = if closed {
            self.product_icons
                .get("chevron-right", icons::CHEVRON_RIGHT)
        } else {
            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
        };
        let header = row()
            .h(px(28.))
            .pl(px(3.))
            .pr(px(6.))
            .flex_shrink_0()
            .child({
                let heading = row()
                    .id("coverage-heading")
                    .named(Role::Button, "Test Coverage")
                    .aria_expanded(!closed)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(3.))
                    .cursor_pointer()
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label(cards::heading(say("Test Coverage"))));
                let shape = parts::Heading {
                    id: "coverage-heading".into(),
                    side: self.view_locations.builtin_side(Builtin::Testing),
                    open: !closed,
                    list: None,
                    toggle: |app: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                        app.coverage.closed ^= true;
                    },
                };
                self.view_heading(shape, heading, cx)
            })
            .child(self.tool_row("coverage", "Test Coverage", cx, |cx| {
                row()
                    .flex_shrink_0()
                    .when(self.coverage.can_filter() && !closed, |row| {
                        row.child(self.fixed_tool(
                            coverage::FILTER,
                            testing::FILTER,
                            "Filter Coverage by Test",
                            cx,
                        ))
                    })
                    .when(!closed, |row| {
                        let sort = self.product_icons.get("sort-precedence", mark(SORT));
                        let collapse = self.product_icons.get("collapse-all", mark(COLLAPSE));
                        row.child(self.fixed_tool(coverage::SORT, sort, "Change Sort Order", cx))
                            .child(self.fixed_tool(
                                coverage::COLLAPSE,
                                collapse,
                                "Collapse All Coverage",
                                cx,
                            ))
                    })
                    .child(self.fixed_tool(
                        coverage::CLOSE,
                        self.product_icons.get("close", icons::CLOSE),
                        "Close Test Coverage",
                        cx,
                    ))
            }));
        let view = col()
            .border_t_1()
            .border_color(rgb(colors.border))
            .child(header);
        if closed {
            return view.flex_shrink_0();
        }
        view.flex_1()
            .min_h_0()
            .children(self.coverage_filter_row(cx))
            .children(self.search_field(List::Coverage, cx))
            .when(self.coverage.rows.is_empty(), |body| {
                body.child(
                    div()
                        .px(px(10.))
                        .text_color(rgb(colors.dim))
                        .child(gpui::text!("No matching files.")),
                )
            })
            .when_some(self.coverage.message.clone(), |body, msg| {
                body.child(
                    roles::said(msg)
                        .px(px(10.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim)),
                )
            })
            .child(
                div()
                    .id("coverage-list")
                    .rows("Test Coverage", self.coverage.tree.rows.len())
                    .flex_1()
                    .min_h_0()
                    .when_some(self.coverage.focus.as_ref(), |s, focus| {
                        s.track_focus(focus)
                    })
                    .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, w, cx| {
                        if app.coverage_key(event, w, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(tree_lines::with_guides(
                        uniform_list(
                            "test-coverage",
                            self.coverage.tree.rows.len(),
                            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                                range.filter_map(|ix| app.coverage_row(ix, cx)).collect()
                            }),
                        )
                        .size_full()
                        .track_scroll(&self.coverage.scroll)
                        .with_decoration(self.bars(&self.coverage.scroll)),
                        self.tree_guides(4., depths, self.coverage.tree.position()),
                    )),
            )
    }

    /// The test whose files are listed. A click chooses another one.
    fn coverage_filter_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let colors = theme::palette(cx);
        let test = self.coverage.filtered_test()?;
        let title = format!("Showing coverage for \"{}\"", test.label);
        let tip = if test.description.is_empty() {
            title.clone()
        } else {
            format!("{title}\n{}", test.description)
        };
        Some(
            row()
                .h(px(24.))
                .pl(px(20.))
                .pr(px(6.))
                .flex_shrink_0()
                .gap(px(5.))
                .child({
                    let test = div()
                        .id("coverage-selected-test")
                        .named(Role::Button, title.clone())
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_color(rgb(colors.link))
                        .cursor_pointer()
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .child(title)
                        .on_click(
                            cx.listener(|app, _, w, cx| app.command(&Cmd(coverage::FILTER), w, cx)),
                        );
                    self.in_header(test, cx)
                })
                .child(self.fixed_tool(coverage::CLEAR_FILTER, icons::CLOSE, "Show All Tests", cx)),
        )
    }

    fn coverage_row(&self, ix: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let Row {
            kind,
            key,
            label,
            depth,
            open,
            sums,
        } = self.coverage.tree.rows.get(ix)?;
        let selected = self.coverage.tree.selected.as_ref() == Some(key);
        let mut tip = vec![label.clone()];
        let mut detail = None;
        let mut faint = false;
        let glyph = match kind {
            Kind::Folder(path) => {
                tip = vec![workspace::full_label(path)];
                (self.file_icons.folder(path, false, *open == Some(true), cx))
                    .map(IntoElement::into_any_element)
            }
            Kind::File(file) => {
                let file = &self.coverage.files[*file].file;
                tip = vec![workspace::full_label(&file.path)];
                detail = (self.coverage.tree.several_tasks).then(|| file.task.clone());
                let language = document::language(&file.path);
                let icon = self.file_icons.file(&file.path, language, cx);
                Some(icon.into_any_element())
            }
            Kind::Function(file, function) => {
                let count = self.coverage.function(*file, *function)?.count;
                faint = count == 0;
                tip.push(match count {
                    0 => "Not executed".into(),
                    1 => "Executed once".into(),
                    count => format!("Executed {count} times"),
                });
                let (glyph, color) = if faint {
                    (
                        UNSET,
                        theme::tint(cx, "testing.iconUnset", 0x848484, 0x848484),
                    )
                } else {
                    (COVERED, colors.sidebar_text)
                };
                Some(icon(mark(glyph), 16., color).into_any_element())
            }
            Kind::Note => None,
        };
        if let Some(sums) = sums {
            tip.extend(sums.lines());
        }
        let more = tip.iter().skip(1).map(String::as_str);
        let task = detail.as_deref().unwrap_or_default();
        let spoken = roles::words([&**label, task].into_iter().chain(more));
        let tip = tip.join("\n");
        let note = matches!(kind, Kind::Note);
        let chevron = div()
            .id("coverage-chevron")
            .size(px(16.))
            .flex_shrink_0()
            .children(open.map(|open| {
                icon(
                    if open {
                        icons::CHEVRON_DOWN
                    } else {
                        icons::CHEVRON_RIGHT
                    },
                    16.,
                    colors.sidebar_text,
                )
            }))
            .when(open.is_some(), |s| {
                s.on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.toggle_coverage_row(ix, cx);
                }))
            });
        let row = list_row(ix, selected, colors)
            .says(spoken)
            .branch(*depth, *open)
            .follows(selected, self)
            .pl(px(4. + self.indent_of(*depth)))
            .gap(px(4.))
            .child(chevron)
            .children(glyph)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .truncate()
                            .when(faint, |s| s.opacity(0.7))
                            .when(note, |s| s.text_color(rgb(colors.dim)))
                            .child(self.found_text(List::Coverage, label, cx)),
                    )
                    .children(detail.map(|detail| {
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(detail)
                    })),
            )
            .children(sums.as_ref().map(|sums| {
                row()
                    .gap(px(4.))
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .child(percent(self.shown_coverage(sums), 2))
                    .child(self.kinds_of_coverage(sums, cx))
            }))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay());
        Some(row.on_click(cx.listener(move |app, _, w, cx| {
            if let Some(focus) = app.coverage.focus.clone() {
                w.focus(&focus, cx);
            }
            app.pick_coverage_row(ix, w, cx);
        })))
    }

    /// Buttons above a file while the toolbar is off.
    pub(super) fn coverage_buttons(
        &self,
        group: usize,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let inline = self.coverage.hits(&doc.editor).is_some();
        let filter = self.coverage.editor_filter(doc);
        if self.coverage_toolbar_enabled() || !inline && !filter {
            return Vec::new();
        }
        let title = match self.coverage.inline {
            true => "Hide Inline Coverage",
            false => "Toggle Inline Coverage",
        };
        let inline = inline.then_some((coverage::INLINE, mark(REPORT), title));
        let title = "Filter Coverage by Test in This Editor";
        let by_test = filter.then_some((coverage::FILTER_EDITOR, testing::FILTER, title));
        let name = format!("coverage-{group}");
        let bar = self.tool_row(name, "Coverage", cx, |cx| {
            let tools = inline.into_iter().chain(by_test);
            let tools = tools.map(|(id, glyph, title)| {
                self.in_header_as(format!("{id}-{group}"), tool(id, glyph, title, cx), cx)
            });
            row().gap(px(4.)).children(tools.collect::<Vec<_>>())
        });
        let test = self.coverage.filtered_test().filter(|_| filter);
        let test = test.map(|test| {
            div()
                .max_w(px(150.))
                .truncate()
                .text_color(rgb(theme::palette(cx).link))
                .child(test.label.clone())
        });
        [div().child(bar)].into_iter().chain(test).collect()
    }

    fn coverage_toolbar_enabled(&self) -> bool {
        self.settings.get("testing.coverageToolbarEnabled", "") == true
    }

    /// A bar above the text of a covered file.
    pub(super) fn coverage_toolbar(
        &self,
        group: usize,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.coverage_toolbar_enabled() {
            return None;
        }
        let colors = theme::palette(cx);
        let file = self.coverage.report(doc)?;
        let sums = Sums::from(file);
        let missing = file.covered < file.total;
        // One that can't do anything now isn't there for the keyboard.
        let press =
            |id: &'static str, button: Stateful<Div>, enabled: bool, cx: &mut Context<Self>| {
                if !enabled {
                    return button.opacity(0.4);
                }
                let run = cx.listener(move |app, _, w, cx| app.command(&Cmd(id), w, cx));
                self.in_header_as(format!("{id}-bar-{group}"), button.on_click(run), cx)
            };
        let action = |id: &'static str, glyph: &[u8], text: String| {
            row()
                .id(id)
                .named(Role::Button, text.clone())
                .h(px(22.))
                .px(px(5.))
                .gap(px(4.))
                .flex_shrink_0()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.hovered(colors))
                .child(icon(glyph, 16., colors.text))
                .child(text)
        };
        let step = |id, glyph, title: &'static str, cx: &mut Context<Self>| {
            let button = tool_button(id, title, cx).child(icon(mark(glyph), 16., colors.icon));
            press(id, button, missing, cx)
        };
        let inline = match self.coverage.inline {
            true => say("Hide Inline"),
            false => say("Show Inline"),
        };
        let tests = match self.coverage.filtered_test() {
            Some(test) => Some(format!("Showing \"{}\"", test.label)),
            None if file.tests.is_empty() => None,
            None => Some(format!(
                "{} test(s) ran code in this file",
                file.tests.len()
            )),
        };
        let tip = sums.lines().join("\n");
        let bar = self.tool_row(format!("coverage-bar-{group}"), "Coverage", cx, |cx| {
            let of_file = div()
                .id("coverage-of-file")
                .named(Role::Paragraph, sums.lines().join(", "))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .child(self.kinds_of_coverage(&sums, cx));
            let up = step(coverage::PREVIOUS, UP, "Go to Previous Uncovered Line", cx);
            let down = step(coverage::NEXT, DOWN, "Go to Next Uncovered Line", cx);
            let inline = action(coverage::INLINE, mark(REPORT), inline.into());
            let inline = press(coverage::INLINE, inline, true, cx);
            let tests = tests.map(|tests| {
                let tests = action(coverage::FILTER_EDITOR, testing::FILTER, tests);
                press(coverage::FILTER_EDITOR, tests, true, cx)
            });
            let again = action(AGAIN, mark(RERUN), "Rerun".into());
            let again = press(AGAIN, again, !self.testing.running, cx);
            row()
                .h(px(30.))
                .flex_shrink_0()
                .px(px(14.))
                .gap(px(6.))
                .overflow_hidden()
                .border_b_1()
                .border_color(rgb(colors.border))
                .text_size(px(12.))
                .children([of_file, up, down, inline])
                .children(tests)
                .child(again)
        });
        Some(bar)
    }

    /// Colors behind the line numbers of a covered file. Place it below them.
    pub(super) fn coverage_gutter(
        &self,
        state: &Entity<EditorState>,
        lines: lines::Lines,
        letters: Letters,
    ) -> Option<impl IntoElement + use<>> {
        let hits = self.coverage.hits(state)?.clone();
        let state = state.clone();
        Some(
            canvas(
                |_, _, _| {},
                move |_, _, w, cx| {
                    let editor = state.read(cx);
                    let Some((left, right)) = lines::column(editor, &lines, &letters, w) else {
                        return;
                    };
                    let Some(rows) = editor.visible_row_range() else {
                        return;
                    };
                    let view = editor.input_bounds();
                    let [covered, missing] =
                        [Part::Covered, Part::Missing].map(|part| tint(cx, part, Place::Gutter));
                    // A solid color would hide the number.
                    let contrast = cx.global::<theme::Active>().kind.starts_with("hc");
                    let right = if contrast { left + px(5.) } else { right };
                    w.with_content_mask(Some(ContentMask { bounds: view }), |w| {
                        for row in guide_layer::visible_rows(editor, rows) {
                            let Some(line) = hits.lines.get(&row) else {
                                continue;
                            };
                            let Some(at) = editor.row_bounds(row) else {
                                continue;
                            };
                            let area = Bounds::new(
                                point(left, at.top()),
                                size(right - left, at.size.height),
                            );
                            match (line.covered, line.missing) {
                                (false, false) => {}
                                (true, false) => w.paint_quad(fill(area, rgba(covered))),
                                (false, true) => w.paint_quad(fill(area, rgba(missing))),
                                (true, true) => {
                                    w.paint_quad(fill(area, rgba(covered)));
                                    let stripes = pattern_slash(rgba(missing), 3., 3.);
                                    w.paint_quad(fill(area, stripes));
                                }
                            }
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    /// Rows with their color in the minimap.
    pub(in crate::workbench) fn coverage_minimap(
        &self,
        editor: &Entity<EditorState>,
        cx: &gpui::App,
    ) -> Vec<(std::ops::Range<usize>, u32)> {
        if self.settings.get("testing.coverageMinimapEnabled", "") == false {
            return Vec::new();
        }
        let hits = self.coverage.hits(editor);
        let stripes = hits.map(|hits| hits.stripes()).unwrap_or_default();
        (stripes.into_iter().take(1024))
            .map(|(rows, part)| (rows, tint(cx, part, Place::Minimap)))
            .collect()
    }
}
