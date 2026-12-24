//! Results of tests, in the panel or below a line of an editor: what the
//! chosen one says, and the tree of them beside it.
use super::*;
use crate::workbench::test_results::{
    Act, Body, CODE, FRAME, HEADER, Kind, RowAction, Snippet, Spot, Viewer, spots_of, worst,
};
use gpui::{AnyElement, AvailableSpace, ScrollHandle, canvas, point, size};
use host::testing::State;
use menus::MenuSpot;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const ERRORED: char = '\u{eb0c}';
const FAILED: char = '\u{ea87}';
const PASSED: char = '\u{eba4}';
const QUEUED: char = '\u{ea82}';
const SKIPPED: char = '\u{ead6}';
const UNSET: char = '\u{eabc}';
const RERUN: char = '\u{ebc0}';
const DEBUG: char = '\u{eba8}';
const OUTPUT: char = '\u{ea85}';
const GO_TO: char = '\u{ea94}';
const PLAY: char = '\u{eb2c}';
const HALT: char = '\u{ead7}';
const UP: char = '\u{eaa1}';
const DOWN: char = '\u{ea9a}';
const COLLAPSE: char = '\u{eac5}';
const CLEAR: char = '\u{eabf}';
const TREE: char = '\u{ebf4}';
const REPORT: char = '\u{ec2e}';

static MARKS: LazyLock<BTreeMap<char, Vec<u8>>> = LazyLock::new(|| {
    let all = [
        ERRORED, FAILED, PASSED, QUEUED, SKIPPED, UNSET, RERUN, DEBUG, OUTPUT, GO_TO, PLAY, HALT,
        UP, DOWN, COLLAPSE, CLEAR, TREE, REPORT,
    ];
    (all.into_iter())
        .filter_map(|ch| Some((ch, icons::codicon(ch)?)))
        .collect()
});

fn mark(ch: char) -> &'static [u8] {
    MARKS.get(&ch).map_or(icons::FILE, |glyph| glyph)
}

fn act_mark(act: Act) -> char {
    match act {
        Act::Output => OUTPUT,
        Act::Cancel => HALT,
        Act::Rerun | Act::RerunFailed => RERUN,
        Act::DebugRun | Act::DebugFailed | Act::Debug => DEBUG,
        Act::GoToTest | Act::GoToMessage => GO_TO,
        Act::Run => PLAY,
    }
}

fn more(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "+ 1 more line".into(),
        count => format!("+ {count} more lines"),
    }
}

/// The text of a message doesn't scroll by itself: all of it is there.
fn scroll_with(handle: ScrollHandle) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |_, area, window, _| {
            window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                if !phase.capture() || !area.should_handle_scroll(window) {
                    return;
                }
                cx.stop_propagation();
                let delta = event.delta.pixel_delta(px(CODE));
                let most = handle.max_offset();
                let at = handle.offset();
                handle.set_offset(point(at.x, (at.y + delta.y).clamp(-most.y, px(0.))));
                window.refresh();
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn state_words(state: Option<State>) -> &'static str {
    match state {
        Some(State::Errored) => "errored",
        Some(State::Failed) => "failed",
        Some(State::Passed) => "passed",
        Some(State::Queued) => "queued",
        Some(State::Skipped) => "skipped",
        Some(State::Running) => "running",
        Some(State::Unset) | None => "",
    }
}

impl Workbench {
    fn state_mark(&self, state: State, cx: &gpui::App) -> gpui::Svg {
        let colors = theme::palette(cx);
        let (glyph, name, usual) = match state {
            State::Errored => (ERRORED, "testing.iconErrored", 0xf14c4c),
            State::Failed => (FAILED, "testing.iconFailed", 0xf14c4c),
            State::Passed => (PASSED, "testing.iconPassed", 0x73c991),
            State::Queued => (QUEUED, "testing.iconQueued", 0xcca700),
            State::Skipped => (SKIPPED, "testing.iconSkipped", 0x848484),
            State::Unset => (UNSET, "testing.iconUnset", 0x848484),
            State::Running => {
                static LOADING: LazyLock<Option<Vec<u8>>> =
                    LazyLock::new(|| icons::codicon('\u{eb19}'));
                let glyph = LOADING.as_deref().unwrap_or(icons::REFRESH);
                return icon(glyph, 16., colors.text);
            }
        };
        let tint = theme::named_color(cx, name, colors.panel).unwrap_or(usual);
        icon(mark(glyph), 16., tint)
    }

    /// The result and the tree, with a line between them that can be moved.
    pub(super) fn results_view(&self, spot: Spot, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let Some((viewer, _)) = self.results.view(spot) else {
            return div();
        };
        if self.results.runs.is_empty() {
            return row()
                .size_full()
                .justify_center()
                .text_color(rgb(colors.dim))
                .child(gpui::text!(
                    "No test results yet. Run a test to see its output here."
                ));
        }
        let content = div()
            .relative()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(self.result_content(spot, viewer, cx))
            .children(self.message_action(viewer, cx));
        let area = self.results.area.clone();
        let whole = row().size_full().relative().items_start().child(
            canvas(move |bounds, _, _| area.set(bounds), |_, _: (), _, _| {})
                .absolute()
                .size_full(),
        );
        if spot == Spot::Peek && !self.results.memory.history {
            return whole.child(content.w_full());
        }
        let left = self.settings.get("testing.resultsView.layout", "") == "treeLeft";
        let split = self.results.memory.split.clamp(0.1, 0.9);
        let content = content.w(relative(split)).flex_shrink(1.).min_w(px(60.));
        let tree = div()
            .flex_1()
            .min_w(px(100.))
            .h_full()
            .overflow_hidden()
            .child(self.results_tree(spot, cx));
        let edge = self
            .sash(("results-edge", spot as usize), true, cx)
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgb(colors.border))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    cx.stop_propagation();
                    app.resizing = Some(Resize::Results);
                }),
            );
        if left {
            whole.child(tree).child(edge).child(content)
        } else {
            whole.child(content).child(edge).child(tree)
        }
    }

    fn result_content(&self, spot: Spot, viewer: &Viewer, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme::palette(cx);
        let framed = !viewer.frames.is_empty();
        let body = match &viewer.body {
            None => return div().into_any_element(),
            Some(Body::Notice(text)) => {
                return div()
                    .px(px(16.))
                    .py(px(8.))
                    .text_color(rgb(colors.dim))
                    .child(*text)
                    .into_any_element();
            }
            Some(Body::Output(screen)) => {
                return div()
                    .size_full()
                    .child(screen.terminal.clone())
                    .into_any_element();
            }
            Some(Body::Compare(editor)) => {
                let numbers = self.settings.get("diffEditor.hideLineNumbers", "") == true;
                let compared = editor.render(numbers, cx);
                if !framed {
                    return div()
                        .size_full()
                        .overflow_hidden()
                        .child(compared.size_full())
                        .into_any_element();
                }
                let failure = (viewer.subject.as_ref()).and_then(|s| self.results.runs.failure(s));
                let lines = failure.map_or(1, |failure| {
                    let sides = [&failure.expected, &failure.actual].map(|side| side.as_deref());
                    let count = |text: Option<&str>| text.unwrap_or_default().lines().count();
                    sides.map(count).into_iter().sum::<usize>()
                });
                let height = (CODE * (lines + 2) as f32 + 28.).min(320.);
                div()
                    .h(px(height))
                    .w_full()
                    .flex_shrink_0()
                    .overflow_hidden()
                    .child(compared.size_full())
            }
            Some(Body::Markdown(source)) => div()
                .px(px(16.))
                .py(px(8.))
                .line_height(px(CODE))
                .child(hints::inert_markdown(source, colors)),
            Some(Body::Message(screen)) => {
                let height = self.settings.terminal_look(cx).height(screen.rows);
                let text = div()
                    .relative()
                    .w_full()
                    .h(px(height))
                    .flex_shrink_0()
                    .child(screen.terminal.clone())
                    .child(scroll_with(viewer.scroll.clone()));
                col()
                    .flex_shrink_0()
                    .child(text)
                    .when(screen.more > 0, |s| {
                        s.child(
                            div()
                                .id("rest-of-message")
                                .named(
                                    Role::Button,
                                    format!("{}. Open in Editor", more(screen.more)),
                                )
                                .px(px(16.))
                                .pb(px(4.))
                                .text_color(rgb(colors.link))
                                .cursor_pointer()
                                .child(format!("{}. Open in Editor", more(screen.more)))
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.command(&Cmd("testing.openMessageInEditor"), w, cx)
                                })),
                        )
                    })
            }
        };
        let frames: Vec<_> = (viewer.frames.iter().enumerate())
            .map(|(ix, frame)| self.result_frame(spot, ix, frame, cx))
            .collect();
        col()
            .id(("result-content", spot as usize))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&viewer.scroll)
            .when(framed, |s| s.child(self.message_header(spot, viewer, cx)))
            .child(body.flex_shrink_0())
            .children(frames)
            .into_any_element()
    }

    /// What an extension offers for the message, over its last lines.
    fn message_action(&self, viewer: &Viewer, cx: &mut Context<Self>) -> Option<Div> {
        let subject = viewer.subject.as_ref()?;
        let failure = self.results.runs.failure(subject)?;
        let target = json!({"run":subject.run, "message":failure.handle?});
        let spot = MenuSpot::new("testing/message/content", failure.content, target);
        self.spot_label(&spot, cx)
    }

    /// The line above a message that has a call stack.
    fn message_header(&self, spot: Spot, viewer: &Viewer, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let test = (viewer.subject.as_ref()).and_then(|subject| self.results.runs.test(subject));
        let label = test.map(|test| test.label.clone()).unwrap_or_default();
        let (run, debug) = test.map_or((false, false), |test| (test.can_run, test.can_debug));
        row()
            .h(px(FRAME))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(4.))
            .bg(rgb(colors.tab))
            .child(
                self.state_mark(
                    (viewer.subject.as_ref().zip(test))
                        .map_or(State::Unset, |(subject, test)| test.state(subject.task)),
                    cx,
                ),
            )
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(run && !self.testing.running, |s| {
                s.child(self.stack_button("testing.callStack.run", RERUN, "Rerun Test", spot, cx))
            })
            .when(debug && !self.testing.running, |s| {
                s.child(self.stack_button("testing.callStack.debug", DEBUG, "Debug Test", spot, cx))
            })
    }

    fn stack_button(
        &self,
        id: &'static str,
        glyph: char,
        title: &'static str,
        spot: Spot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        tool_button(id, title, cx)
            .size(px(20.))
            .child(icon(mark(glyph), 16., theme::palette(cx).text))
            .on_click(cx.listener(move |app, _, _, cx| app.run_stack(id, spot, cx)))
    }

    /// One place of the call stack, with the code around it.
    fn result_frame(
        &self,
        spot: Spot,
        ix: usize,
        frame: &Snippet,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let path = frame.at.as_ref().and_then(|at| at.path.clone());
        let file = match (&path, &frame.at) {
            (Some(path), _) => Some(name(path)),
            (None, Some(at)) => at.uri.rsplit('/').next().map(str::to_owned),
            _ => None,
        };
        let known = frame.at.is_some();
        let at = frame.at.as_ref().map(|at| at.start).unwrap_or_default();
        let tip = path.map(|path| {
            let line = at.line + 1;
            format!(
                "{}:{line}",
                self.workspace.project.relative(&path).display()
            )
        });
        let header = row()
            .id("frame")
            .h(px(FRAME))
            .flex_shrink_0()
            .px(px(6.))
            .gap(px(5.))
            .bg(rgb(colors.tab))
            .border_t_1()
            .border_color(rgb(colors.border))
            .when(known, |s| {
                s.named(Role::Button, frame.label.clone())
                    .aria_expanded(frame.open)
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| app.toggle_frame(spot, ix, cx)))
                    .child(icon(
                        if frame.open {
                            icons::CHEVRON_DOWN
                        } else {
                            icons::CHEVRON_RIGHT
                        },
                        14.,
                        colors.text,
                    ))
            })
            .child(div().min_w_0().truncate().child(frame.label.clone()))
            .children(file.map(|file| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(format!("{file}:{}", at.line + 1))
            }))
            .when_some(tip, |s, tip| {
                s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .when(known, |s| {
                s.child(
                    tool_button("open-frame", "Open File", cx)
                        .size(px(20.))
                        .child(icon(mark(GO_TO), 16., colors.text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.open_frame(spot, ix, None, w, cx);
                        })),
                )
            });
        let open = frame.open && known;
        let missing = open && frame.lines.is_empty();
        col()
            .id(("test-frame", ix))
            .flex_shrink_0()
            .child(header)
            .when(missing, |s| {
                s.child(
                    div()
                        .h(px(CODE))
                        .px(px(16.))
                        .text_color(rgb(colors.dim))
                        .child(format!("Line {} column {}", at.line + 1, at.character + 1)),
                )
            })
            .when(open && !missing, |s| {
                s.children(frame.lines.iter().enumerate().map(|(offset, text)| {
                    let line = frame.first + offset;
                    let own = line == at.line;
                    let bg = theme::named_color(
                        cx,
                        "editor.stackFrameHighlightBackground",
                        colors.editor,
                    );
                    row()
                        .id(("frame-line", offset))
                        .named(Role::ListItem, format!("{} {text}", line + 1))
                        .aria_selected(own)
                        .h(px(CODE))
                        .w_full()
                        .flex_shrink_0()
                        .overflow_hidden()
                        .cursor_pointer()
                        .bg(rgb(colors.editor))
                        .when(own, |s| {
                            s.bg(rgb(bg.unwrap_or(colors.selected))).outlined(colors)
                        })
                        .font_family(fonts::mono(cx))
                        .text_size(px(12.))
                        .child(
                            div()
                                .w(px(44.))
                                .flex_shrink_0()
                                .pr(px(10.))
                                .text_align(gpui::TextAlign::Right)
                                .text_color(rgb(colors.line_number))
                                .child((line + 1).to_string()),
                        )
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_color(rgb(colors.editor_text))
                                .child(text.replace('\t', "    ")),
                        )
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.open_frame(spot, ix, Some(line), w, cx)
                        }))
                }))
            })
    }

    fn results_tree(&self, spot: Spot, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some((_, tree)) = self.results.view(spot) else {
            return div().id("no-results");
        };
        let (focus, scroll) = match &self.results.peek {
            Some(peek) if spot == Spot::Peek => (&peek.focus, &peek.scroll),
            _ => (&self.results.focus, &self.results.scroll),
        };
        let depths = tree.rows.iter().map(|row| row.depth).collect();
        div()
            .id(("test-results", spot as usize))
            .rows("Test Results", tree.rows.len())
            .size_full()
            .track_focus(focus)
            .on_key_down(cx.listener(move |app, event: &gpui::KeyDownEvent, w, cx| {
                if app.result_key(spot, &event.keystroke, w, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(tree_lines::with_guides(
                uniform_list(
                    ("test-results-tree", spot as usize),
                    tree.rows.len(),
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|ix| app.result_row(spot, ix, cx))
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(scroll),
                self.tree_guides(5., depths, tree.position()),
            ))
    }

    fn result_row(&self, spot: Spot, ix: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let results = &self.results;
        let (_, tree) = results.view(spot)?;
        let row = tree.rows.get(ix)?;
        let selected = tree.selected.as_ref() == Some(&row.key);
        let mut state = None;
        let mut past = false;
        let open = self.coverage.is_open();
        let (label, description) = match row.kind {
            Kind::Coverage if open => ("Close Test Coverage".to_owned(), String::new()),
            Kind::Coverage => ("View Test Coverage".to_owned(), String::new()),
            Kind::Older(1) => ("1 older result".to_owned(), String::new()),
            Kind::Older(count) => (format!("{count} older results"), String::new()),
            Kind::Run(run) => {
                past = true;
                state = Some(worst(&results.runs[run]));
                (results.runs[run].name.clone(), String::new())
            }
            Kind::Task(run, task) => {
                let task = &results.runs[run].tasks[task];
                state = task.running.then_some(State::Running);
                (task.name.clone(), String::new())
            }
            Kind::Test {
                run,
                task,
                test,
                message,
            } => {
                let test = &results.runs[run].tests[test];
                state = Some(test.state(task));
                let parents = test.parents.join(" ‹ ");
                let message = message.map(|ix| test.failures[ix].title.0.clone());
                let description = match message {
                    Some(message) if parents.is_empty() => message,
                    Some(message) => format!("{message} @ {parents}"),
                    None => parents,
                };
                (test.label.clone(), description)
            }
            Kind::Message {
                run, test, message, ..
            } => {
                let failure = &results.runs[run].tests[test].failures[message];
                let (line, rest) = &failure.title;
                (line.clone(), more(*rest))
            }
        };
        let tip = if description.is_empty() {
            label.clone()
        } else {
            format!("{label}\n{description}")
        };
        let key = row.key.clone();
        let acts = results.acts(row.kind, spot);
        let busy = self.testing.running;
        let menu = acts.clone();
        let menu_key = key.clone();
        let spots = spots_of(&results.runs, row.kind);
        let added = |cx: &mut Context<Self>| {
            let buttons = spots.iter();
            let buttons = buttons.map(|at| self.spot_buttons(at, "result-row", selected, cx));
            buttons.flatten().collect::<Vec<_>>()
        };
        let focus = match &results.peek {
            Some(peek) if spot == Spot::Peek => &peek.focus,
            _ => &results.focus,
        };
        let name = format!("result-{}", spot as usize);
        let bar = self.row_buttons(name, selected.then_some(focus), &key);
        let line = list_row(ix, selected, colors)
            .says(roles::words([&*label, &description, state_words(state)]))
            .branch(row.depth, row.open)
            .follows(selected, self)
            .group("result-row")
            .pl(px(6. + self.indent_of(row.depth)))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(
                div()
                    .w(px(14.))
                    .flex_shrink_0()
                    .children(row.open.map(|open| {
                        icon(
                            if open {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON_RIGHT
                            },
                            14.,
                            colors.text,
                        )
                    })),
            )
            .children(state.map(|state| self.state_mark(state, cx)))
            .when(row.kind == Kind::Coverage, |s| {
                let glyph = if open { icons::CLOSE } else { mark(REPORT) };
                s.child(icon(glyph, 16., colors.text))
            })
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(relative(0.7))
                    .truncate()
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(description),
            )
            .children(acts.into_iter().enumerate().map(|(at, act)| {
                let action = RowAction {
                    act,
                    spot,
                    key: key.clone(),
                };
                // Nothing else can run now.
                let off = busy
                    && !matches!(
                        act,
                        Act::Output | Act::Cancel | Act::GoToTest | Act::GoToMessage
                    );
                let button = tool_button(("result-act", at), act.title(past), cx)
                    .size(px(20.))
                    .invisible()
                    .group_hover("result-row", |s| s.visible())
                    .when(selected, |s| s.visible())
                    .when(off, |s| s.opacity(0.4))
                    .child(icon(mark(act_mark(act)), 16., colors.text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        if !off {
                            app.act_on_result(&action, w, cx);
                        }
                    }));
                self.in_row(at, button, cx)
            }))
            .children(added(cx));
        Some(
            bar.close(line, cx)
                .on_mouse_down(MouseButton::Right, {
                    cx.listener(move |app, _, w, cx| {
                        let mut native = NativeMenu::new();
                        for act in &menu {
                            let action = RowAction {
                                act: *act,
                                spot,
                                key: menu_key.clone(),
                            };
                            native = native.menu(act.title(past), Box::new(action));
                        }
                        for spot in &spots {
                            native = app.spot_menu(native, spot);
                        }
                        if !native.is_empty() {
                            menu_key::show("result", native, w.mouse_position(), w, cx);
                        }
                    })
                })
                .on_click(cx.listener({
                    let key = row.key.clone();
                    move |app, _, w, cx| {
                        let focus = match &app.results.peek {
                            Some(peek) if spot == Spot::Peek => &peek.focus,
                            _ => &app.results.focus,
                        };
                        w.focus(&focus.clone(), cx);
                        app.pick_result(spot, &key, w, cx);
                    }
                })),
        )
    }

    /// Buttons beside the tabs of the panel.
    pub(super) fn results_tools(&self, s: Div, bar: &Bar, cx: &mut Context<Self>) -> Div {
        let tool = |id, glyph: &[u8], title, cx: &mut _| self.head_tool(bar, id, glyph, title, cx);
        s.children(tool(
            "testing.toggleResultsViewLayout",
            mark(TREE),
            "Toggle Tree Position",
            cx,
        ))
        .children(tool(
            "testing.clearTestResults",
            self.product_icons.get("clear-all", mark(CLEAR)),
            "Clear All Results",
            cx,
        ))
    }

    /// A result below its line in the editor.
    pub(super) fn test_peek_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (line, rows) = self.test_peek_rows(editor, cx)?;
        // Comments of the line come first.
        let above: usize = (self.review_rows(editor, cx).iter())
            .filter(|(at, ..)| *at == line)
            .map(|(_, rows, _)| rows)
            .sum();
        let widget = self.test_peek_widget(cx)?;
        let editor = editor.clone();
        Some(
            canvas(
                move |_, window, cx| {
                    let state = editor.read(cx);
                    let bounds = state.input_bounds();
                    let (h, row) = (state.line_height()?, state.row_bounds(line)?);
                    let top = row.bottom() + h * above as f32;
                    let height = h * rows as f32;
                    if top >= bounds.bottom() || top + height <= bounds.top() {
                        return None;
                    }
                    let area = size(bounds.size.width, height);
                    let mut layer = div()
                        .w(area.width)
                        .h(area.height)
                        .child(widget)
                        .into_any_element();
                    layer.prepaint_as_root(
                        point(bounds.left(), top),
                        area.map(AvailableSpace::Definite),
                        window,
                        cx,
                    );
                    Some(layer)
                },
                |_, layer: Option<AnyElement>, window, cx| {
                    if let Some(mut layer) = layer {
                        layer.paint(window, cx);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    fn test_peek_widget(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = theme::palette(cx);
        let peek = self.results.peek.as_ref()?;
        let subject = peek.viewer.subject.as_ref()?;
        let failure = self.results.runs.failure(subject);
        let test = self.results.runs.test(subject);
        let (title, about) = match failure {
            Some(failure) => (
                failure.title.0.clone(),
                test.map(|test| test.label.clone()).unwrap_or_default(),
            ),
            None => ("Test Output".to_owned(), String::new()),
        };
        let edge = theme::named_color(cx, "testing.peekBorder", colors.editor)
            .or_else(|| theme::named_color(cx, "editorError.foreground", colors.editor))
            .unwrap_or(0xf14c4c);
        let several = self.results.runs.several_messages();
        let stack = !peek.viewer.frames.is_empty();
        let header = row()
            .h(px(HEADER))
            .flex_shrink_0()
            .pl(px(12.))
            .pr(px(6.))
            .gap(px(8.))
            .bg(gpui::rgba(edge << 8 | 0x1a))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(about),
            )
            .child(self.tool_row("test-peek", "Test Results", cx, |cx| {
                row()
                    .flex_shrink_0()
                    .gap(px(2.))
                    .when(several, |s| {
                        s.child(self.fixed_tool(
                            "testing.goToPreviousMessage",
                            mark(UP),
                            "Go to Previous Test Failure",
                            cx,
                        ))
                        .child(self.fixed_tool(
                            "testing.goToNextMessage",
                            mark(DOWN),
                            "Go to Next Test Failure",
                            cx,
                        ))
                    })
                    .child(self.fixed_tool(
                        "testing.toggleTestingPeekHistory",
                        mark(QUEUED),
                        "Toggle Test History in Peek",
                        cx,
                    ))
                    .when(stack, |s| {
                        s.child(self.fixed_tool(
                            "testing.collapsePeekStack",
                            mark(COLLAPSE),
                            "Collapse Stack Frames",
                            cx,
                        ))
                    })
                    .child(self.fixed_tool(
                        "testing.openMessageInEditor",
                        mark(GO_TO),
                        "Open in Editor",
                        cx,
                    ))
                    .child(self.fixed_tool(
                        "editor.closeTestPeek",
                        self.product_icons.get("close", icons::CLOSE),
                        "Close",
                        cx,
                    ))
            }));
        Some(
            col()
                .id("test-peek")
                .named(Role::Region, "Test Results")
                .occlude()
                .size_full()
                .overflow_hidden()
                .bg(rgb(colors.panel))
                .text_color(rgb(colors.text))
                .text_size(px(13.))
                .border_t_1()
                .border_b_1()
                .border_color(rgb(edge))
                .track_focus(&peek.focus)
                // The editor below has its own menu and cursor.
                .cursor_default()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.results_view(Spot::Peek, cx)),
                )
                .into_any_element(),
        )
    }
}
