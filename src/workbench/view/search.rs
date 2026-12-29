use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::menus::{items::Facts, rows::tools};
use crate::workbench::search::results::{Item, Key, Row};
use find_view as command;
use gpui::{App, HighlightStyle, InteractiveText, StyledText, rgba};

/// Above this width, buttons may follow the text of a row.
const WIDE: f32 = 1_000.;
const ROW: f32 = 22.;

pub(super) fn snippet(hit: &workspace::search::Match, cx: &App) -> StyledText {
    let mut code = StyledText::new(hit.text.clone());
    if !hit.highlight.is_empty() {
        code = code.with_highlights([(hit.highlight.clone(), found(cx))]);
    }
    code
}

fn found(cx: &App) -> HighlightStyle {
    HighlightStyle {
        background_color: marked(cx, "editor.findMatchHighlightBackground", 0x60),
        ..Default::default()
    }
}

/// High contrast has lines around such text. Here it gets a shade of them.
fn marked(cx: &App, name: &str, alpha: u32) -> Option<gpui::Hsla> {
    Some(rgba(theme::mark(cx, name, alpha)).into())
}

/// The line of a match with the old and the new text next to each other.
/// Which part of a notebook a match is in, for a screen reader.
fn cell_words(cell: &workspace::search::cells::InCell) -> String {
    let number = cell.index + 1;
    match cell.area {
        workspace::search::cells::Area::Output(_) => format!("output of cell {number}"),
        _ => format!("cell {number}"),
    }
}

fn replaced(hit: &workspace::search::Match, new: &str, cx: &App) -> StyledText {
    let mut new: String = new.chars().take(250).collect();
    if new.contains('\n') {
        new = new.replace("\r\n", "↵").replace('\n', "↵");
    }
    let (old, end) = (hit.highlight.clone(), hit.highlight.end);
    let text = format!("{}{new}{}", &hit.text[..end], &hit.text[end..]);
    let removed = HighlightStyle {
        background_color: marked(cx, "diffEditor.removedTextBackground", 0x40),
        strikethrough: Some(gpui::StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        ..Default::default()
    };
    let added = HighlightStyle {
        background_color: marked(cx, "diffEditor.insertedTextBackground", 0x40),
        ..Default::default()
    };
    let parts = [(old, removed), (end..end + new.len(), added)];
    let parts = parts.into_iter().filter(|(range, _)| !range.is_empty());
    StyledText::new(text).with_highlights(parts.collect::<Vec<_>>())
}

/// A sentence with words that can be clicked.
#[derive(Default)]
struct Message {
    text: String,
    links: Vec<(std::ops::Range<usize>, Link)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Link {
    Editor,
    Everywhere,
    Settings,
    Excludes,
    Folder,
}

impl Message {
    fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            links: vec![],
        }
    }

    fn link(mut self, text: &str, link: Link) -> Self {
        let start = self.text.len();
        self.text += text;
        self.links.push((start..self.text.len(), link));
        self
    }

    fn then(mut self, text: &str) -> Self {
        self.text += text;
        self
    }
}

fn nothing_found(open: bool, include: &str, exclude: &str) -> String {
    let place = if open { " in open editors" } else { "" };
    match (include.is_empty(), exclude.is_empty()) {
        (true, true) if open => "No results found in open editors.".into(),
        (true, true) => "No results found. Review your settings for configured exclusions \
                         and check your gitignore files."
            .into(),
        (false, true) if open => format!("No results found{place} matching '{include}'."),
        (false, true) => format!("No results found in '{include}'."),
        (true, false) => format!("No results found{place} excluding '{exclude}'."),
        (false, false) if open => {
            format!("No results found{place} matching '{include}' excluding '{exclude}'.")
        }
        (false, false) => format!("No results found in '{include}' excluding '{exclude}'."),
    }
}

impl Workbench {
    /// How the search has ended, for a screen reader.
    pub(in crate::workbench) fn search_words(&self, cx: &App) -> String {
        let state = &self.search;
        if let Some(error) = &state.error {
            return error.clone();
        }
        let mut words = match state.matches.is_empty() {
            true => {
                let include = state.include.read(cx).value();
                let exclude = state.exclude.read(cx).value();
                nothing_found(state.only_open, include.trim(), exclude.trim())
            }
            false => format!("Search returned {}", state.result_summary()),
        };
        if let Some(note) = &state.note {
            words = format!("{}. {note}", words.trim_end_matches('.'));
        }
        words
    }

    /// What the view says about the search, above its results.
    fn search_messages(&self, cx: &App) -> Vec<Message> {
        let state = &self.search;
        let count = state.matches.len();
        let term = state.query.read(cx).value();
        let mut messages = vec![];
        if state.applying {
            let progress = self.found.notice.clone();
            let text = progress.unwrap_or_else(|| "Replacing…".into());
            messages.push(Message::new(text));
        } else if let Some(error) = &state.error {
            messages.push(Message::new(error.clone()));
        } else if count > 0 {
            let text = format!("{} - ", state.result_summary());
            messages.push(Message::new(text).link("Open in editor", Link::Editor));
        } else if let Some(notice) = self.found.notice.clone().filter(|_| !state.searching) {
            messages.push(Message::new(notice));
            if state.truncated {
                messages.push(Message::new(
                    "The result set only contains a subset of all matches. Be more specific in \
                     your search to narrow down the results.",
                ));
            }
        } else if state.searching {
            messages.push(Message::new(say("Searching…")));
        } else if self.found.asked.is_some() && !self.found.everything_dismissed() {
            let include = state.include.read(cx).value();
            let exclude = state.exclude.read(cx).value();
            let text = nothing_found(state.only_open, include.trim(), exclude.trim()) + " ";
            let filtered = !include.trim().is_empty() || !exclude.trim().is_empty();
            let message = Message::new(text);
            messages.push(match filtered || state.only_open {
                true => message.link(say("Search again in all files"), Link::Everywhere),
                false => message.link(say("Open Settings"), Link::Settings),
            });
        }
        if let Some(note) = state.note.as_ref().filter(|_| !term.is_empty()) {
            messages.push(Message::new(note.clone()));
        }
        if state.ignore_excludes && !term.is_empty() {
            let text = "Exclude settings and ignore files are disabled (";
            messages.push(Message::new(text).link("enable", Link::Excludes).then(")"));
        }
        if self.workspace.project.is_empty() {
            let text = "You have not opened or specified a folder. Only open files are \
                        currently searched. ";
            messages.push(Message::new(text).link("Open Folder", Link::Folder));
        }
        messages
    }

    pub(in crate::workbench) fn search_link(
        &mut self,
        link: Link,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match link {
            Link::Editor => self.command(&Cmd(search_editor::HANDOFF), w, cx),
            Link::Everywhere => {
                self.search.only_open = false;
                for input in [&self.search.include, &self.search.exclude] {
                    (input.clone()).update(cx, |input, cx| input.set_value("", w, cx));
                }
                self.run_search(cx);
                w.focus(&self.search.query.focus_handle(cx), cx);
            }
            Link::Settings => self.show_settings(Some("search.exclude"), w, cx),
            Link::Excludes => self.command(&Cmd(command::EXCLUDES), w, cx),
            Link::Folder => self.command(&Cmd("folder"), w, cx),
        }
    }

    fn search_message(&self, ix: usize, message: Message, cx: &Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let style = HighlightStyle {
            color: Some(rgb(colors.link).into()),
            ..Default::default()
        };
        let (ranges, links): (Vec<_>, Vec<_>) = message.links.into_iter().unzip();
        let parts = ranges.iter().map(|range| (range.clone(), style));
        let info = theme::line(cx, "search.resultsInfoForeground");
        let text = StyledText::new(message.text).with_highlights(parts.collect::<Vec<_>>());
        let app = cx.entity().downgrade();
        div()
            .text_color(info)
            .child(InteractiveText::new(("search-message", ix), text).on_click(
                ranges,
                move |link, w, cx| {
                    let link = links[link];
                    let _ = app.update(cx, |app, cx| app.search_link(link, w, cx));
                },
            ))
    }

    fn search_toggle(
        &self,
        id: &'static str,
        name: &str,
        glyph: char,
        title: &'static str,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        let button = option_button(id, title, active, cx)
            .size(px(20.))
            .child(icon(glyph, 16., colors.option_icon(active)))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.search_command(id, w, cx)
            }));
        self.in_header(button, cx)
    }

    /// The button for the parts of notebooks to search.
    fn cell_filters(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let on = self.found.cells != Default::default();
        let glyph = self.product_icons.get("filter", icons::drawn('\u{eaf1}'));
        let button = option_button("search-cell-filters", "Notebook Find Filters", on, cx)
            .size(px(20.))
            .child(icon(glyph, 16., colors.option_icon(on)))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                app.cell_filters_menu(w, cx);
            }));
        self.in_header(button, cx)
    }

    fn search_fields(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.search;
        let mac = cfg!(target_os = "macos");
        let key = |mac_title, title| if mac { mac_title } else { title };
        let toggles = row()
            .gap(px(1.))
            .child(self.search_toggle(
                command::CASE,
                "case-sensitive",
                '\u{eab1}',
                key("Match Case (⌥⌘C)", "Match Case (Alt+C)"),
                state.case,
                cx,
            ))
            .child(self.search_toggle(
                command::WORD,
                "whole-word",
                '\u{eb7e}',
                key("Match Whole Word (⌥⌘W)", "Match Whole Word (Alt+W)"),
                state.word,
                cx,
            ))
            .child(self.search_toggle(
                command::REGEX,
                "regex",
                '\u{eb38}',
                key(
                    "Use Regular Expression (⌥⌘R)",
                    "Use Regular Expression (Alt+R)",
                ),
                state.regex,
                cx,
            ));
        let toggles = toggles.when(self.filters_cells(), |s| s.child(self.cell_filters(cx)));
        let chevron = match state.replacing {
            true => self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
            false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
        };
        let replace = tool_button("search-replace", "Toggle Replace", cx)
            .w(px(18.))
            .h_full()
            .child(icon(chevron, 16., colors.icon))
            .on_click(cx.listener(|app, _, w, cx| {
                app.search.replacing ^= true;
                let field = match app.search.replacing {
                    true => &app.search.replacement,
                    false => &app.search.query,
                };
                w.focus(&field.focus_handle(cx), cx);
                app.run_search(cx);
            }));
        let replace = self.in_header(replace, cx);
        let query = Input::new(&state.query)
            .field(colors)
            .cleanable(true)
            .suffix(toggles);
        let fields = col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(query)
            .when(state.replacing, |s| s.child(self.replace_field(cx)));
        let filtered = state.ignore_excludes
            || state.only_open
            || !state.include.read(cx).value().is_empty()
            || !state.exclude.read(cx).value().is_empty();
        let details = tool_button("search-filters", "Toggle Search Details", cx)
            .h(px(18.))
            .when(filtered && !state.filters, |s| s.chosen(colors))
            .child(icon(
                self.product_icons.get("ellipsis", icons::ELLIPSIS),
                16.,
                colors.icon,
            ))
            .on_click(cx.listener(|app, _, w, cx| {
                app.search_command(command::DETAILS, w, cx);
            }));
        let details = self.in_header(details, cx);
        let details = (row().mx(px(10.)).h(px(18.)).child(spacer())).child(details);
        col()
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                row()
                    .items_stretch()
                    .pl(px(2.))
                    .pr(px(10.))
                    .child(replace)
                    .child(fields),
            )
            .child(details)
            .when(state.filters, |s| {
                let open = self.search_toggle(
                    command::ONLY_OPEN,
                    "book",
                    '\u{eaa4}',
                    "Search Only in Open Editors",
                    state.only_open,
                    cx,
                );
                let excludes = self.search_toggle(
                    command::EXCLUDES,
                    "exclude",
                    '\u{eae5}',
                    "Use Exclude Settings and Ignore Files",
                    !state.ignore_excludes,
                    cx,
                );
                let field = |input, suffix| {
                    let input = Input::new(input)
                        .field(colors)
                        .cleanable(true)
                        .suffix(suffix);
                    div().ml(px(20.)).mr(px(10.)).mb(px(3.)).child(input)
                };
                s.child(field(&state.include, open))
                    .child(field(&state.exclude, excludes))
            })
    }

    fn replace_field(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.search;
        let preserve = self.search_toggle(
            command::PRESERVE,
            "preserve-case",
            '\u{eb2e}',
            match cfg!(target_os = "macos") {
                true => "Preserve Case (⌥⌘P)",
                false => "Preserve Case (Alt+P)",
            },
            state.preserve_case,
            cx,
        );
        let ready = !state.matches.is_empty() && !state.applying && !state.searching;
        let glyph = self
            .product_icons
            .get("replace-all", icons::drawn('\u{eb3c}'));
        let title = match cfg!(target_os = "macos") {
            true => "Replace All… (⌥⌘Enter)",
            false => "Replace All… (Ctrl+Alt+Enter)",
        };
        let input = Input::new(&state.replacement)
            .field(colors)
            .cleanable(true)
            .suffix(preserve);
        let all = tool_button("search-all", title, cx)
            .when(!ready, |s| s.opacity(0.4))
            .child(icon(glyph, 16., colors.icon))
            .on_click(cx.listener(move |app, _, w, cx| {
                app.command(&Cmd(replacement::REVIEW), w, cx);
            }));
        row()
            .gap(px(3.))
            .child(div().flex_1().min_w_0().child(input))
            .child(match ready {
                true => self.in_header(all, cx),
                false => all,
            })
    }

    pub(super) fn search_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let messages = self.search_messages(cx).into_iter().enumerate();
        let messages: Vec<_> = messages
            .map(|(ix, message)| self.search_message(ix, message, cx))
            .collect();
        let wide = self.search_wide();
        let rows = uniform_list(
            "search-rows",
            self.found.results.rows().len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let rows = range.filter_map(|ix| app.search_row(ix, wide, cx));
                rows.collect()
            }),
        );
        let rows = rows.size_full().track_scroll(&self.found.scroll);
        let list = (div().flex_1().min_h_0()).child(self.dress(List::Search, rows, cx));
        #[cfg(feature = "smoke")]
        let list = list.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.found.bounds = bounds;
        }));
        let list = list
            .id("search-list")
            .rows("Search Results", self.found.results.rows().len())
            .key_context("SearchResults")
            .track_focus(&self.found.focus);
        col()
            .key_context("SearchSidebar")
            .flex_1()
            .min_h_0()
            .child(self.search_fields(cx))
            .child(
                col()
                    .flex_shrink_0()
                    .mx(px(12.))
                    .my(px(4.))
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .children(messages),
            )
            .child(list)
    }

    /// Whether the buttons of a row stand beside its text.
    pub(super) fn search_wide(&self) -> bool {
        self.side_width(Sidebar::Search) > WIDE
            && self.settings.get("search.actionsPosition", "") == "auto"
    }

    pub(super) fn search_row(
        &self,
        ix: usize,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let colors = self.list_colors(&self.found.focus, cx);
        let results = &self.found.results;
        let found = results.rows().get(ix)?;
        let matches = &self.search.matches;
        let hit = matches.get(found.hits.start)?;
        let key = found.key(matches)?;
        let selected = results.is_chosen(&key);
        let cursor = results.cursor.as_ref() == Some(&key);
        let held = selected && self.has_keyboard(&self.found.focus);
        let generation = self.search.generation;
        let group = SharedString::from(format!("search-row-{ix}"));
        let spoken = match &found.item {
            Item::Folder { name, files, .. } => {
                roles::words([name.as_ref(), &roles::counted(*files, "file")])
            }
            Item::File => {
                let path = self.workspace.project.label(&hit.path);
                let matches = match found.hits.len() {
                    1 => "1 match".to_owned(),
                    count => format!("{count} matches"),
                };
                roles::words([&path, &matches])
            }
            Item::Hit => {
                let line = format!("line {}", hit.start.line + 1);
                let cell = hit.cell.as_ref().map(cell_words).unwrap_or_default();
                roles::words([&*hit.text, &cell, &line])
            }
        };
        let is_branch = !matches!(found.item, Item::Hit);
        let line = list_row(ix, selected, colors)
            .says(spoken)
            .branch(found.depth, is_branch.then_some(found.open))
            .follows(cursor, self)
            .relative()
            .group(group.clone())
            .h(px(ROW))
            .pl(px(8. + self.indent_of(found.depth)))
            .text_color(rgb(colors.row_text(selected, colors.sidebar_text)))
            .when(cursor && (!selected || results.many()), |s| {
                s.border_1().border_color(gpui::rgba(colors.row_line))
            });
        let badge = |count: usize| {
            div()
                .flex_shrink_0()
                .px(px(5.))
                .rounded(px(8.))
                .counted(colors)
                .text_size(px(10.))
                .child(count.to_string())
        };
        let chevron = match found.open {
            true => self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
            false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
        };
        let arrow = icon(chevron, 16., colors.sidebar_text);
        let chevron = div()
            .id("chevron")
            .child(icon(chevron, 16., colors.sidebar_text))
            .when(self.waits_to_expand(), |s| {
                s.on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    if app.search.generation == generation {
                        app.toggle_row(ix);
                        cx.notify();
                    }
                }))
            });
        let chevron = match self.is_pinned(List::Search, ix) {
            true => self.fold_mark((List::Search, ix), arrow, cx),
            false => chevron,
        };
        let at = cursor.then_some(&key);
        let actions = self.search_actions(ix, found, at, cx);
        let actions = actions.when(!selected && !cursor, |s| {
            s.invisible().group_hover(group, |s| s.visible())
        });
        let (inline, aside) = match wide {
            true => (Some(actions), None),
            false => {
                let back = if selected {
                    colors.selected
                } else {
                    colors.hover
                };
                let actions = actions.absolute().right_0().top_0().h_full();
                let actions = actions.pr(px(list_bars::ROOM));
                (None, Some(actions.bg(rgb(back))))
            }
        };
        let line = match &found.item {
            Item::Folder { path, name, files } => {
                let root = self.workspace.project.is_root(path);
                line.gap(px(4.))
                    .child(chevron)
                    .children(self.file_icons.folder(path, root, found.open, cx))
                    .child(div().truncate().child(name.clone()))
                    .children(inline)
                    .map(|s| self.mark_file(s, path, (In::Search, held), cx))
                    .child(spacer())
                    .child(badge(*files))
            }
            Item::File => {
                let path = &hit.path;
                let place = match self.search_as_tree() {
                    true => None,
                    false => self.folder_label(path),
                };
                line.gap(px(4.))
                    .child(chevron)
                    .child(self.file_icons.file(path, document::language(path), cx))
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w_full()
                            .truncate()
                            .child(name(path)),
                    )
                    .children(place.map(|place| {
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(place)
                    }))
                    .children(inline)
                    .map(|s| self.mark_file(s, path, (In::Search, held), cx))
                    .child(spacer())
                    .child(badge(found.hits.len()))
            }
            Item::Hit => {
                let code = match hit.replacement.as_ref() {
                    Some(new) if self.search.replacing => replaced(hit, new, cx),
                    _ => snippet(hit, cx),
                };
                let more = hit.end.line - hit.start.line;
                let mut place = String::new();
                if self.settings.get("search.showLineNumbers", "") == true {
                    place = format!("{}:", hit.start.line + 1);
                }
                if more > 0 {
                    place += &format!("+{more}");
                }
                line.pl(px(26. + self.indent_of(found.depth)))
                    .child(div().min_w_0().truncate().text_size(px(12.)).child(code))
                    .children(inline)
                    .child(spacer())
                    .when(!place.is_empty(), |s| {
                        s.child(label(place).flex_shrink_0().text_color(rgb(colors.dim)))
                    })
            }
        };
        let tip = match &found.item {
            Item::Hit => hit.text.trim().to_owned(),
            Item::Folder { path, .. } => self.path_tip(path),
            Item::File => self.path_tip(&hit.path),
        };
        let line = self.drag_found(line.children(aside), ix, cx);
        Some(
            self.tip(line, (List::Search, ix), tip, cx)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        if app.search.generation == generation {
                            app.search_menu(ix, event.position, w, cx);
                        }
                    }),
                )
                .map(|s| {
                    clicks::both(s, cx, move |app, event, w, cx| {
                        if app.search.generation == generation {
                            app.search_row_clicked(ix, event, w, cx);
                        }
                    })
                }),
        )
    }

    /// The folder of a file, short enough to tell it from others.
    pub(super) fn folder_label(&self, path: &Path) -> Option<String> {
        let folder = self.workspace.project.label(path.parent()?);
        (!folder.is_empty()).then_some(folder)
    }

    fn search_actions(
        &self,
        ix: usize,
        found: &Row,
        at: Option<&Key>,
        cx: &mut Context<Self>,
    ) -> Div {
        let drawing = self.row_buttons("search-row", at.map(|_| &self.found.focus), &at);
        let bar = self.row_bar(toolbars::rows::SEARCH, cx);
        let color = theme::palette(cx).sidebar_text;
        let generation = self.search.generation;
        let button =
            |id: &'static str, title: &'static str, name, glyph, cx: &mut Context<Self>| {
                let glyph = self.product_icons.get(name, glyph);
                let button = tool_button(id, title, cx)
                    .size(px(20.))
                    .child(icon(glyph, 15., color))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        if app.search.generation == generation {
                            app.run_on_row(ix, id, w, cx);
                        }
                    }));
                let run = Some(Box::new(Cmd(id)) as Box<dyn gpui::Action>);
                self.on_row(&bar, id, (id, title), run, button, cx)
            };
        let facts = Facts::default().with(self.result_facts(found));
        let buttons = tools("SearchActionContext", &facts).into_iter();
        let buttons = buttons.filter_map(|tool| {
            let (name, glyph) = match tool.id {
                command::REPLACE => ("replace", icons::drawn('\u{eb3d}')),
                command::REMOVE => ("close", icons::CLOSE),
                _ => ("replace-all", icons::drawn('\u{eb3c}')),
            };
            button(tool.id, tool.title, name, glyph, cx)
        });
        let buttons = row()
            .flex_shrink_0()
            .gap(px(1.))
            .children(buttons.collect::<Vec<_>>());
        drawing.close(buttons, cx)
    }

    /// Buttons in the header of the view.
    pub(super) fn search_buttons(
        &self,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> impl Iterator<Item = Stateful<Div>> + use<> {
        let color = theme::palette(cx).text;
        let mut button = |id: &'static str, title: &'static str, name, glyph, on: bool| {
            let glyph = self.product_icons.get(name, glyph);
            let button = tool_button(id, title, cx)
                .when(!on, |s| s.opacity(0.4))
                .child(icon(glyph, 16., color))
                .on_click(cx.listener(move |app, _, w, cx| {
                    if on {
                        app.command(&Cmd(id), w, cx);
                    }
                }));
            let run = on.then(|| Box::new(Cmd(id)) as Box<dyn gpui::Action>);
            self.on_bar_as(bar, id, toolbars::plain(title), run, button, cx)
        };
        let results = !self.search.matches.is_empty();
        let asked = self.found.asked.is_some();
        let (tree, open) = (self.search_as_tree(), self.found.results.any_open());
        let refresh = if self.search.searching && self.found.slow {
            button(
                replacement::CANCEL,
                "Cancel Search (Esc)",
                "search-stop",
                icons::CLOSE,
                true,
            )
        } else {
            button(
                command::REFRESH,
                "Refresh",
                "refresh",
                icons::REFRESH,
                asked,
            )
        };
        let shape = if tree {
            let glyph = icons::drawn('\u{eb84}');
            button(command::LIST, "View as List", "list-flat", glyph, results)
        } else {
            let glyph = icons::drawn('\u{eb86}');
            button(command::TREE, "View as Tree", "list-tree", glyph, results)
        };
        let fold = if open || !results {
            let glyph = icons::COLLAPSE;
            button(
                command::COLLAPSE,
                "Collapse All",
                "collapse-all",
                glyph,
                results,
            )
        } else {
            let glyph = icons::expand_all();
            button(command::EXPAND, "Expand All", "expand-all", glyph, true)
        };
        let buttons = [
            refresh,
            button(
                command::CLEAR,
                "Clear Search Results",
                "clear-all",
                icons::drawn('\u{eabf}'),
                asked,
            ),
            button(
                command::FROM_VIEW,
                "Open New Search Editor",
                "new-file",
                icons::NEW_FILE,
                true,
            ),
            shape,
            fold,
        ];
        buttons.into_iter().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_list_says_where_it_looked() {
        let text = |open, include, exclude| nothing_found(open, include, exclude);
        assert!(text(false, "", "").starts_with("No results found. Review"));
        assert_eq!(text(true, "", ""), "No results found in open editors.");
        assert_eq!(text(false, "src", ""), "No results found in 'src'.");
        assert_eq!(
            text(true, "src", "*.md"),
            "No results found in open editors matching 'src' excluding '*.md'."
        );
        let message = Message::new("a ").link("b", Link::Editor).then(" c");
        assert_eq!(message.text, "a b c");
        assert_eq!(message.links, [(2..3, Link::Editor)]);
    }
}
