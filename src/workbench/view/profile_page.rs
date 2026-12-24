//! The page that manages profiles, a list beside the details of one of them.
use super::*;
use profiles::{
    Part, Profile,
    page::{Act, Draft, GEAR, ICONS, Page, Source, glyph},
};

const MAX_FOLDERS: usize = 200;
const MAX_EXTENSIONS: usize = 200;

/// A small button. `on` marks the choice that is in effect.
fn choice(
    id: (&'static str, usize),
    title: impl Into<SharedString>,
    act: Act,
    on: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let p = theme::palette(cx);
    let title = title.into();
    div()
        .id(id)
        .named(Role::Button, title.clone())
        .when(on, |s| s.aria_selected(true))
        .max_w_full()
        .cursor_pointer()
        .text_size(px(12.))
        .px(px(9.))
        .py(px(3.))
        .rounded(px(2.))
        .map(|s| match on {
            true => s.filled(p).outlined(p),
            false => s.bg(rgb(p.input)).text_color(rgb(p.text)).lined(p.edge),
        })
        .hover(move |s| s.bg(rgb(if on { p.button_hover } else { p.hover })))
        .child(div().truncate().child(title))
        .on_click(cx.listener(move |app, _, w, cx| app.profile_action(act.clone(), w, cx)))
}

fn hinted(button: Stateful<Div>, hint: String) -> Stateful<Div> {
    button
        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
}

fn choices() -> Div {
    row().flex_wrap().gap(px(5.)).min_w_0()
}

fn field(title: &'static str, about: Option<&'static str>, colors: theme::Palette) -> Div {
    col()
        .gap(px(5.))
        .min_w_0()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(colors.bright))
                .child(title),
        )
        .children(about.map(|about| {
            div()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(about)
        }))
}

/// A field that is on or off.
fn switch(
    id: &'static str,
    title: &'static str,
    about: &'static str,
    act: Act,
    on: bool,
    cx: &mut Context<Workbench>,
) -> Div {
    let p = theme::palette(cx);
    field(title, None, p).child(
        row()
            .id(id)
            .named(Role::CheckBox, about)
            .aria_toggled(if on {
                gpui::accesskit::Toggled::True
            } else {
                gpui::accesskit::Toggled::False
            })
            .gap(px(8.))
            .cursor_pointer()
            .child(
                row()
                    .size(px(16.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(p.dim))
                    .text_size(px(12.))
                    .when(on, |s| s.filled(p).child("✓")),
            )
            .child(div().min_w_0().child(about))
            .on_click(cx.listener(move |app, _, w, cx| app.profile_action(act.clone(), w, cx))),
    )
}

impl Workbench {
    fn profile_row(
        &self,
        ix: usize,
        profile: Option<&Profile>,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = theme::palette(cx);
        let id = profile.map(|profile| profile.id.clone());
        let shown = page.chosen == id;
        let draft = page.draft.as_ref();
        let (name, icon_name) = match (profile, draft) {
            (Some(profile), _) => (profile.name.clone(), profile.icon.as_deref()),
            (None, Some(draft)) => (draft.name.clone(), draft.icon.as_deref()),
            _ => Default::default(),
        };
        let used = id.as_deref() == Some(self.profiles.id());
        let tint = if shown { p.active_text } else { p.text };
        row()
            .id(("profile", ix))
            .named(
                Role::TreeItem,
                roles::words([&*name, if used { "Active" } else { "" }]),
            )
            .aria_position_in_set(ix)
            .aria_selected(shown)
            .follows(shown, self)
            .h(px(28.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(3.))
            .cursor_pointer()
            .text_color(rgb(tint))
            .map(|s| match shown {
                true => s.bg(rgb(p.active)).outlined(p),
                false => s.hover(move |s| s.hovered(p)),
            })
            .child(icon(glyph(icon_name), 16., tint))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(used, |s| {
                s.child(
                    row()
                        .gap(px(4.))
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .child(icon(icons::drawn('\u{eab2}'), 13., tint))
                        .child("Active"),
                )
            })
            .on_click(
                cx.listener(move |app, _, w, cx| app.profile_action(Act::Show(id.clone()), w, cx)),
            )
    }

    pub(super) fn profiles_view(
        &self,
        page: &Page,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = theme::palette(cx);
        let all = self.sorted_profiles();
        let mut rows: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(ix, profile)| self.profile_row(ix, Some(profile), page, cx))
            .collect();
        if page.draft.is_some() {
            rows.push(self.profile_row(all.len(), None, page, cx));
        }
        let count = rows.len();
        let list = col()
            .w(px((width * 0.32).clamp(120., 260.)))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(rgb(p.border))
            .child(
                row().px(px(12.)).py(px(12.)).child(
                    button_base("new-profile", "New Profile", cx)
                        .w_full()
                        .on_click(cx.listener(|app, _, w, cx| app.profile_action(Act::New, w, cx))),
                ),
            )
            .child(
                col()
                    .id("profile-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(6.))
                    .gap(px(1.))
                    .children(rows),
            );
        let stored = page.chosen.as_ref();
        let stored = stored.and_then(|id| all.iter().find(|profile| profile.id == *id));
        row()
            .id("profiles")
            .rows("Profiles", count)
            .track_focus(&page.focus)
            .on_key_down(cx.listener(Self::profile_key))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .items_start()
            .text_size(px(13.))
            .child(list)
            .child(
                col()
                    .id("profile-details")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .p(px(18.))
                    .gap(px(18.))
                    .map(|area| match (stored, &page.draft) {
                        (Some(profile), _) => {
                            area.children(self.stored_profile_details(profile, page, cx))
                        }
                        (None, Some(draft)) => {
                            area.children(self.new_profile_details(draft, page, &all, cx))
                        }
                        _ => area,
                    }),
            )
    }

    fn profile_heading(&self, name: String, note: Option<&'static str>, cx: &gpui::App) -> Div {
        let p = theme::palette(cx);
        row()
            .gap(px(10.))
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .text_color(rgb(p.bright))
                    .child(name),
            )
            .children(note.map(|note| {
                div()
                    .flex_shrink_0()
                    .px(px(6.))
                    .rounded(px(3.))
                    .bg(rgb(p.input))
                    .text_size(px(11.))
                    .text_color(rgb(p.dim))
                    .child(note)
            }))
    }

    fn name_and_icon(&self, chosen: Option<&str>, page: &Page, cx: &mut Context<Self>) -> [Div; 2] {
        let p = theme::palette(cx);
        let red = theme::named(cx, "errorForeground", p.editor);
        let name = field("Name", None, p)
            .child(div().max_w(px(360.)).child(Input::new(&page.name).field(p)))
            .children(
                page.problem
                    .clone()
                    .map(|problem| div().text_size(px(12.)).text_color(rgb(red)).child(problem)),
            );
        let current = hinted(
            choice(("profile-icon", 0), "Change…", Act::Icons, false, cx),
            "Click to change icon".into(),
        );
        let mut image = field(
            "Icon",
            Some("Profile icon to be shown in the activity bar"),
            p,
        )
        .child(
            row()
                .gap(px(10.))
                .child(icon(glyph(chosen), 20., p.text))
                .child(current),
        );
        if page.picks_icon {
            let all = [("settings-gear", GEAR)];
            let all = all.iter().chain(ICONS).enumerate();
            image = image.child(
                row()
                    .flex_wrap()
                    .max_w(px(420.))
                    .gap(px(2.))
                    .children(all.map(|(ix, &(name, glyph))| {
                        let act = Act::Icon((ix > 0).then_some(name));
                        let on = chosen.unwrap_or("settings-gear") == name;
                        tool_button(("profile-icon-choice", ix), name, cx)
                            .size(px(28.))
                            .when(on, |s| s.bg(rgb(p.active)).outlined(p))
                            .child(icon(icons::drawn(glyph), 16., p.text))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.profile_action(act.clone(), w, cx)
                            }))
                    })),
            );
        }
        [name, image]
    }

    fn stored_profile_details(
        &self,
        profile: &Profile,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let p = theme::palette(cx);
        let used = self.profiles.id() == profile.id;
        let mut parts = vec![self.profile_heading(
            profile.name.clone(),
            profile.is_default().then_some("Built-in"),
            cx,
        )];
        let mut actions = choices()
            .child(choice(
                ("profile-window", 0),
                "Open New Window with this Profile",
                Act::Window,
                false,
                cx,
            ))
            .child(choice(
                ("profile-duplicate", 0),
                "Duplicate…",
                Act::Duplicate,
                false,
                cx,
            ));
        if used {
            // An export has what this window uses.
            actions = actions.child(choice(
                ("profile-export", 0),
                "Export…",
                Act::Export,
                false,
                cx,
            ));
        }
        if !profile.is_default() {
            actions = actions.child(choice(
                ("profile-delete", 0),
                "Delete",
                Act::Delete,
                false,
                cx,
            ));
        }
        parts.push(actions);
        if !profile.is_default() {
            parts.extend(self.name_and_icon(profile.icon.as_deref(), page, cx));
        }
        parts.push(switch(
            "profile-use",
            "Use for Current Window",
            "Use this profile for the current window",
            Act::Use,
            used,
            cx,
        ));
        parts.push(switch(
            "profile-new-windows",
            "Use for New Windows",
            "Use this profile as the default for new windows",
            Act::NewWindows,
            self.new_window_profile() == Some(&profile.name),
            cx,
        ));
        let mut contents = field("Contents", None, p);
        for (ix, part) in Part::ALL.into_iter().enumerate() {
            let shared = profile.shared.has(part);
            let mut sources = choices();
            if !profile.is_default() {
                for (at, source, name) in [
                    (0, Source::Default, "Default"),
                    (1, Source::Own, &profile.name),
                ] {
                    let hint = if at == 0 {
                        format!("Use {} from the Default profile", part.title())
                    } else {
                        format!("Use {} from the {name} profile", part.title())
                    };
                    let on = shared == (source == Source::Default);
                    sources = sources.child(hinted(
                        choice(
                            (part.title(), at),
                            name.to_owned(),
                            Act::Take(part, source),
                            on,
                            cx,
                        ),
                        hint,
                    ));
                }
            }
            let open = match part {
                Part::Snippets => Some("Choose File"),
                // The view has the extensions of the window.
                Part::Extensions => used.then_some("Show in Extensions View"),
                _ => Some("Open JSON"),
            };
            let open =
                open.map(|title| choice(("profile-open", ix), title, Act::Open(part), false, cx));
            contents = contents.child(self.content_row(part, sources.children(open), cx));
        }
        parts.push(contents);
        parts.push(self.profile_extensions(profile, page, cx));
        parts.push(self.profile_folders(profile, cx));
        parts
    }

    fn content_row(&self, part: Part, sources: Div, cx: &gpui::App) -> Div {
        let p = theme::palette(cx);
        row()
            .flex_wrap()
            .gap(px(8.))
            .child(
                div()
                    .w(px(150.))
                    .text_color(rgb(p.text))
                    .child(part.title()),
            )
            .child(sources)
    }

    fn profile_extensions(&self, profile: &Profile, page: &Page, cx: &mut Context<Self>) -> Div {
        let p = theme::palette(cx);
        let rows = &page.extensions;
        let own = !profile.is_default() && !profile.shared.has(Part::Extensions);
        let none = rows.list.is_empty();
        let about = match (own, none) {
            (true, false) => "This profile has these extensions in every folder",
            (true, true) => "This profile has no extensions",
            (false, false) => {
                "The Default profile has extensions for each folder. These are those of this one"
            }
            (false, true) => {
                "The Default profile has extensions for each folder. This one has none"
            }
        };
        let mut area = field("Extensions", Some(about), p);
        if let Some(problem) = &rows.problem {
            return area.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(0xf48771))
                    .child(problem.clone()),
            );
        }
        for (ix, row_) in rows.list.iter().take(MAX_EXTENSIONS).enumerate() {
            let act = Act::Extension(row_.id.clone());
            let off = if row_.off { "Disabled" } else { "" };
            let all = if row_.everywhere { "All Profiles" } else { "" };
            let detail = [&*row_.id, &*row_.version, all, off];
            let detail = detail.into_iter().filter(|text| !text.is_empty());
            let detail = detail.collect::<Vec<_>>().join(" · ");
            area = area.child(
                row()
                    .id(("profile-extension", ix))
                    .link(roles::words([&*row_.name, &*detail]), cx)
                    .gap(px(8.))
                    .min_w_0()
                    .rounded(px(3.))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(260.))
                            .truncate()
                            .child(row_.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(p.dim))
                            .child(detail),
                    )
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.profile_action(act.clone(), w, cx)),
                    ),
            );
        }
        let rest = rows.list.len().saturating_sub(MAX_EXTENSIONS);
        area.children((rest > 0).then(|| {
            div()
                .text_color(rgb(p.dim))
                .child(format!("{rest} more are not shown"))
        }))
    }

    fn profile_folders(&self, profile: &Profile, cx: &mut Context<Self>) -> Div {
        let p = theme::palette(cx);
        let folders: Vec<_> = self.profiles.folders(&profile.id);
        let about = if folders.is_empty() {
            "No folders or workspaces are using this profile"
        } else {
            "Following folders and workspaces are using this profile"
        };
        let rest = folders.len().saturating_sub(MAX_FOLDERS);
        let mut area = field("Folders & Workspaces", Some(about), p);
        for (ix, folder) in folders.into_iter().take(MAX_FOLDERS).enumerate() {
            let text = folder.paths().iter().map(|path| path.display().to_string());
            let text = text.collect::<Vec<_>>().join(", ");
            let tool = |id: &'static str, title: &'static str, ch: char, act: Act| {
                tool_button((id, ix), title, cx)
                    .child(icon(icons::drawn(ch), 15., p.text))
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.profile_action(act.clone(), w, cx)),
                    )
            };
            area = area.child(
                row()
                    .id(("profile-folder", ix))
                    .gap(px(4.))
                    .min_w_0()
                    .rounded(px(3.))
                    .hover(move |s| s.hovered(p))
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(tool(
                        "folder-window",
                        "Open in New Window",
                        '\u{eb7f}',
                        Act::OpenFolder(folder.clone()),
                    ))
                    .child(tool(
                        "folder-change",
                        "Change Profile",
                        '\u{ea73}',
                        Act::MoveFolder(folder.clone()),
                    ))
                    .child(tool(
                        "folder-forget",
                        "Delete Path",
                        '\u{ea76}',
                        Act::ForgetFolder(folder.clone()),
                    )),
            );
        }
        if rest > 0 {
            area = area.child(
                div()
                    .text_color(rgb(p.dim))
                    .child(format!("{rest} more are not shown")),
            );
        }
        area.child(choices().child(choice(
            ("profile-add-folder", 0),
            "Add Folder",
            Act::AddFolder,
            false,
            cx,
        )))
    }

    fn new_profile_details(
        &self,
        draft: &Draft,
        page: &Page,
        all: &[Profile],
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let p = theme::palette(cx);
        let mut parts = vec![self.profile_heading(draft.name.clone(), None, cx)];
        parts.extend(self.name_and_icon(draft.icon.as_deref(), page, cx));
        let from = draft.from.as_ref().map(|profile| &profile.id);
        let mut origins = choices().child(choice(
            ("profile-from", 0),
            "None",
            Act::From(None),
            from.is_none(),
            cx,
        ));
        for (ix, profile) in all.iter().enumerate() {
            origins = origins.child(choice(
                ("profile-from", ix + 1),
                profile.name.clone(),
                Act::From(Some(profile.clone())),
                from == Some(&profile.id),
                cx,
            ));
        }
        parts.push(
            field(
                "Copy from",
                Some("Select the profile source from which you want to copy contents"),
                p,
            )
            .child(origins),
        );
        let mut contents = field("Contents", None, p);
        for part in Part::ALL {
            let title = part.title();
            let mut sources = choices();
            let copy = draft.from.as_ref().map(|from| {
                (
                    Source::Copy,
                    format!("{} (Copy)", from.name),
                    format!("Copy {title} from the {} profile", from.name),
                )
            });
            let rest = [
                (
                    Source::Default,
                    "Default".to_owned(),
                    format!("Use {title} from the Default profile"),
                ),
                (Source::Own, "None".into(), format!("Create empty {title}")),
            ];
            for (at, (source, name, hint)) in copy.into_iter().chain(rest).enumerate() {
                sources = sources.child(hinted(
                    choice(
                        (title, at),
                        name,
                        Act::Take(part, source),
                        draft.source(part) == source,
                        cx,
                    ),
                    hint,
                ));
            }
            contents = contents.child(self.content_row(part, sources, cx));
        }
        parts.push(contents);
        let ready = page.problem.is_none() && !draft.is_busy();
        let create = match draft.is_busy() {
            true => "Copying Extensions…",
            false => "Create",
        };
        parts.push(
            choices()
                .child(
                    choice(("profile-create", 0), create, Act::Create, true, cx)
                        .when(!ready, |s| s.opacity(0.5)),
                )
                .child(choice(
                    ("profile-cancel", 0),
                    "Cancel",
                    Act::Cancel,
                    false,
                    cx,
                )),
        );
        parts
    }
}
