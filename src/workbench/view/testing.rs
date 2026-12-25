use super::*;
use crate::workbench::{list_commands::List, menus::MenuSpot, test_tree};
use host::testing::Watch;
use test_tree::spot_of;

pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"><path d="M8 2h8m-6 0v7l-7 11q-1 2 2 2h14q3 0 2-2L14 9V2M7 14h10"/></svg>"#;
pub(super) const RUN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 2v12l10-6z"/></svg>"#;
pub(super) const STOP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="3" y="3" width="10" height="10" rx="1.5"/></svg>"#;

pub(super) const FILTER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.2" stroke-linejoin="round" d="M1.5 2h13L10 8v4l-4 2V8z"/></svg>"#;

const WATCH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.3" d="M13.5 6A6 6 0 1 0 14 9M10 6h4V2"/><path d="M6 5v6l5-3z"/></svg>"#;
const WATCHING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.3" d="M13.5 6A6 6 0 1 0 14 9M10 6h4V2"/><rect x="6" y="6" width="4" height="4"/></svg>"#;

fn run_color(cx: &gpui::App) -> u32 {
    theme::named(cx, "testing.runAction", theme::palette(cx).sidebar)
}

/// The commands for all tests, with what extensions add to each kind of run.
const ALL: [(&str, &str); 3] = [
    ("testing.runAll", "Run All Tests"),
    ("testing.debugAll", "Debug All Tests"),
    ("testing.coverageAll", "Run All Tests with Coverage"),
];

fn run_spots() -> impl Iterator<Item = MenuSpot> {
    let groups = ["run", "debug", "coverage"].into_iter().enumerate();
    groups.map(|(number, group)| {
        let target = json!({"group":group});
        MenuSpot::new("testing/profiles/context", Some(number), target)
    })
}

impl Workbench {
    /// Below it are the ways to run all tests that extensions add.
    pub(super) fn run_choices(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let mut spots = run_spots();
        spots.find(|spot| !self.spot_entries(spot).is_empty())?;
        let button = tool_button("testing-run-choices", "Select Configuration…", cx)
            .w(px(16.))
            .child(icon(
                self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                14.,
                theme::palette(cx).icon,
            ))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                app.open_menu("run-all", app.run_all_menu(), w, cx);
            }));
        Some(self.in_header(button, cx))
    }

    pub(in crate::workbench) fn run_all_menu(&self) -> NativeMenu {
        let menu = NativeMenu::new();
        let menu = ALL.into_iter().fold(menu, |menu, (id, title)| {
            menu.menu(title, Box::new(Cmd(id)))
        });
        let menu = menu.separator().menu(
            "Select Default Test Profiles…",
            Box::new(Cmd("testing.selectDefaultTestProfiles")),
        );
        run_spots().fold(menu, |menu, spot| self.spot_menu(menu, &spot))
    }

    /// Views and orders, below what no longer has a button of its own.
    pub(super) fn tests_more(&self, bar: &Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let bar = bar.clone();
        let button = tool_button("tests-more", "Views and More Actions…", cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                cx.stop_propagation();
                let stack = app.view_locations.guests(Builtin::Testing);
                let menu = app.tests_menu_above(bar.above());
                let menu = app.stack_menu_after(menu, &stack, None);
                app.open_menu_at("tests-more", menu, event.position(), w, cx);
            }));
        self.in_header(button, cx)
    }

    /// The buttons that run what the view shows: the command, its title and its icon.
    pub(super) fn shown_runs(&self) -> Vec<(&'static str, &'static str, &'static str, char)> {
        let tests = &self.testing;
        let mut runs = vec![(
            "testing.runSelected",
            "Run Tests",
            "testing-run-all-icon",
            '\u{eb9e}',
        )];
        runs.extend(tests.can_debug.then_some((
            "testing.debugSelected",
            "Debug Tests",
            "testing-debug-all-icon",
            '\u{eba8}',
        )));
        runs.extend(tests.can_cover.then_some((
            "testing.coverageSelected",
            "Run Tests with Coverage",
            "testing-coverage-all-icon",
            '\u{ec2d}',
        )));
        runs
    }

    pub(super) fn continuous_control(
        &self,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.testing.watching {
            let (id, title) = ("testing.startContinuousRun", "Start Continuous Run");
            return self.head_tool(bar, id, WATCH, title, cx);
        }
        let (id, title) = ("testing.stopContinuousRun", "Stop Continuous Run");
        let button = tool_button(id, title, cx)
            .child(icon(WATCHING, 16., theme::palette(cx).link))
            .on_click(cx.listener(move |app, _, w, cx| app.command(&Cmd(id), w, cx)));
        self.on_bar(bar, id, title, button, cx)
    }

    pub(super) fn testing_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let body = col().flex_1().min_h_0().text_size(px(13.));
        let historical = self.testing.historical.as_ref();
        if self.testing.items.is_empty()
            && historical.is_none()
            && !self.filters_tests()
            && self.coverage.files.is_empty()
        {
            let text = "No tests discovered. Open a project with a testing extension enabled.";
            let own = [
                Item::own("", 5., &[(text, "")]),
                Item::own("", 10., &[("Show Extensions", "extensions")]),
            ];
            return body.children(self.empty_view("workbench.view.testing", &own, cx));
        }
        let empty = self.testing.items.is_empty() && historical.is_none() && self.filters_tests();
        let body = body
            .child(self.test_filter_bar(cx))
            .when(empty, |body| body.child(self.no_match(cx)));
        body.when_some(historical, |body, past| {
            let id = past.id.clone();
            body.child(
                col()
                    .gap(px(4.))
                    .px(px(10.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(rgb(colors.border))
                    .child(
                        row()
                            .gap(px(5.))
                            .child({
                                let back = tool_button("live-results", "Back to Live Results", cx)
                                    .child(icon(icons::ARROW_LEFT, 16., colors.text))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.test_action("live", None, cx)
                                    }));
                                self.in_header(back, cx)
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(past.title.clone()),
                            )
                            .when(!self.testing.running, |row| {
                                let again =
                                    tool_button("rerun-historical", "Rerun These Tests", cx)
                                        .child(icon(RUN, 16., run_color(cx)))
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.test_action("rerun", Some(&id), cx)
                                        }));
                                row.child(self.in_header(again, cx))
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(past.time.clone()),
                    )
                    .child(div().text_size(px(12.)).child(past.summary.clone())),
            )
        })
        .when(!self.testing.items.is_empty(), |body| {
            let tree = uniform_list(
                "testing-tree",
                self.testing.items.len(),
                cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                    let count = app.testing.items.len();
                    let rows = range.start.min(count)..range.end.min(count);
                    rows.map(|ix| app.test_row(ix, cx)).collect()
                }),
            );
            body.child(
                col()
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.test_tree.focus)
                    .child(self.dress(
                        List::Tests,
                        tree.size_full().track_scroll(&self.test_tree.scroll),
                        cx,
                    )),
            )
        })
        .when(!self.coverage.files.is_empty(), |body| {
            body.child(self.coverage_view(cx))
        })
    }

    fn test_filter_bar(&self, cx: &mut Context<Self>) -> Div {
        use crate::workbench::test_filter::{FUZZY, HIDDEN, TERMS, Toggle};
        let colors = theme::palette(cx);
        row()
            .flex_shrink_0()
            .px(px(10.))
            .pb(px(5.))
            .gap(px(4.))
            .text_size(px(12.))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.test_filter.query)
                        .field(colors)
                        .cleanable(true),
                ),
            )
            .child({
                let hides = self.testing.hides;
                let filters = tool_button("test-filters", "More Filters...", cx)
                    .when(hides, |s| s.chosen(colors))
                    .child(icon(FILTER, 16., colors.text))
                    .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                        let mut menu = NativeMenu::new();
                        for (term, label) in TERMS {
                            let on = app.has_filter_term(term);
                            menu = menu.menu_with_check(label, on, Box::new(Toggle(term)));
                        }
                        let (fuzzy, shown) = (Box::new(Toggle(FUZZY)), Box::new(Toggle(HIDDEN)));
                        let menu = menu
                            .separator()
                            .menu_with_check(FUZZY, app.has_filter_term(FUZZY), fuzzy)
                            .separator();
                        let title = "Show Hidden Tests";
                        let menu = match app.testing.hides {
                            true => menu.menu_with_check(title, app.has_filter_term(HIDDEN), shown),
                            false => menu.menu_with_disabled(title, true, shown),
                        };
                        let all = Box::new(Cmd(test_view::UNHIDE_ALL));
                        menu.menu_with_disabled("Unhide All Tests", !app.testing.hides, all)
                            .show(event.position(), w, cx);
                    }));
                self.in_header(filters, cx)
            })
    }

    /// Shown when the filter leaves no test.
    fn no_match(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let file = self.filters_active_file();
        col()
            .px(px(14.))
            .gap(px(8.))
            .text_color(rgb(colors.dim))
            .child(gpui::text!(if file {
                "No tests were found in this file."
            } else {
                "No tests match the filter."
            }))
            .when(file, |s| {
                let id = "show-workspace-tests";
                let all = button_base(id, "Show Workspace Tests", cx)
                    .on_click(cx.listener(|app, _, w, cx| app.toggle_test_filter("@doc", w, cx)));
                s.child(self.reachable(id, all, cx))
            })
    }

    pub(super) fn test_row(&self, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let item = &self.testing.items[ix];
        let old = if item.outdated { ".retired" } else { "" };
        let status = |kind| theme::named(cx, &format!("testing.icon{kind}{old}"), colors.sidebar);
        let state = if item.busy { "running" } else { &item.state };
        let (mark, tint) = match state {
            "passed" => ("✓", status("Passed")),
            "failed" => ("✕", status("Failed")),
            "errored" => ("✕", status("Errored")),
            "running" => ("●", colors.link),
            "queued" => ("…", status("Queued")),
            "skipped" => ("⊘", status("Skipped")),
            _ if !item.error.is_empty() => ("!", status("Errored")),
            _ => ("○", status("Unset")),
        };
        let id = item.id.clone();
        let toggle = item.expandable;
        let selected = self.test_tree.selected.as_ref() == Some(&item.id);
        let title = if item.error.is_empty() {
            test_tree::told(item)
        } else {
            item.error.clone()
        };
        let note = item.description.as_deref().unwrap_or_default();
        let spoken = roles::words([&*test_tree::told(item), note, &item.error]);
        let inks = item_look::Colors {
            text: colors.sidebar_text,
            marked: colors.link,
        };
        let bar = self.row_buttons("test", selected.then_some(&self.test_tree.focus), &id);
        let line = row()
            .id(("test", ix))
            .role(Role::TreeItem)
            .says(spoken)
            .branch(item.depth, toggle.then_some(item.expanded))
            .group("test-row")
            .w_full()
            .h(px(24.))
            .pl(px(4. + self.indent_of(item.depth)))
            .pr(px(list_bars::ROOM))
            .gap(px(4.))
            .when(selected, |s| s.chosen(colors))
            .when(!selected, |s| s.hover(|s| s.hovered(colors)))
            .when(item.hidden, |s| s.opacity(0.8))
            .cursor_pointer();
        let line = self
            .tip(line, (List::Tests, ix), title, cx)
            .on_click(cx.listener(move |app, event, w, cx| app.click_test(ix, event, w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.show_test_menu(ix, event.position, w, cx);
                }),
            )
            .child(
                div()
                    .id(("test-arrow", ix))
                    .w(px(14.))
                    .flex_shrink_0()
                    .when(toggle, |s| {
                        s.child(icon(
                            if item.expanded {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON_RIGHT
                            },
                            14.,
                            colors.sidebar_text,
                        ))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if app.is_pinned(List::Tests, ix) {
                                return app.fold_pinned(List::Tests, ix, w, cx);
                            }
                            app.test_action("toggle", Some(&id), cx);
                        }))
                    }),
            )
            .child(div().text_color(rgb(tint)).child(mark))
            .child(self.icon_text(&item.label, &Default::default(), &item.icons, inks, 14.))
            .when_some(item.description.clone(), |s, text| {
                s.child(tree_row::beside(text, cx))
            })
            .child(spacer())
            .when_some(item.duration, |s, duration| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(test_tree::time(duration)),
                )
            })
            .when(item.hidden, |s| {
                let eye = self
                    .product_icons
                    .get("testing-hidden", icons::drawn('\u{eae7}'));
                s.child(
                    div()
                        .flex_shrink_0()
                        .group_hover("test-row", |s| s.invisible())
                        .child(icon(eye, 15., colors.dim)),
                )
            })
            .when_some(item.watch, |s, watch| {
                let id = item.id.clone();
                let (tip, glyph, tint) = match watch {
                    Watch::Active => ("Stop Continuous Run", WATCHING, colors.link),
                    Watch::Inherited => ("Continuous Run enabled by parent", WATCH, colors.dim),
                    Watch::Available => (
                        "Start Continuous Run (Shift-click to choose profiles)",
                        WATCH,
                        colors.text,
                    ),
                };
                let button = tool_button(("watch-test", ix), tip, cx)
                    .size(px(20.))
                    .child(icon(glyph, 15., tint))
                    .when(watch != Watch::Active && !selected, |s| {
                        s.invisible().group_hover("test-row", |s| s.visible())
                    })
                    .when(watch != Watch::Inherited, |s| {
                        s.on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let op = if watch == Watch::Active {
                                "unwatch"
                            } else if event.modifiers().shift {
                                "watchUsing"
                            } else {
                                "watch"
                            };
                            app.test_action(op, Some(&id), cx);
                        }))
                    });
                s.child(match watch {
                    Watch::Inherited => button,
                    _ => self.in_row("watch", button, cx),
                })
            })
            .children(self.spot_buttons(&spot_of(item), "test-row", selected, cx))
            .when(item.runnable && !self.testing.running, |s| {
                let id = item.id.clone();
                let button = row()
                    .id(("run-test", ix))
                    .named(Role::Button, "Run Test")
                    .size(px(20.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded(px(3.))
                    .hover(|s| s.chosen(colors))
                    .tooltip(|w, cx| Tooltip::new("Run Test").build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .child(icon(RUN, 15., run_color(cx)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.test_action("run", Some(&id), cx);
                    }));
                s.child(self.in_row("run", button, cx))
            });
        bar.close(line, cx)
    }
}
