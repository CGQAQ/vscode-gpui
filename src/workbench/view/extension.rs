//! Extension details live in an ordinary editor tab. README content is untrusted.
use super::*;
use crate::registry::details::Details;
use crate::workbench::browsers::web_link;
use crate::workbench::details::{Changelog, ExtensionPage, Images, PageState, Section};
use crate::workbench::gallery::{auto, page::BUTTONS};
use gpui_kit::component::text::{TextView, TextViewState};

mod features;
mod find;
mod related;
mod there;
use super::report::choice;

// Wrapped header controls and optional metadata move the buttons. Record
// the visible label inside each clickable row for native pointer checks.
#[cfg(feature = "smoke")]
fn measure_button(button: Div, key: String, cx: &Context<Workbench>) -> Div {
    button.on_children_prepainted(cx.processor(
        move |app, children: Vec<gpui::Bounds<gpui::Pixels>>, w, _| {
            if let Some(Tab::Extension(page)) = app.tabs.get_mut(app.active)
                && let Some(label) = children.first()
            {
                page.button_bounds
                    .insert(key.clone(), label.intersect(&w.content_mask().bounds));
            }
        },
    ))
}

// This resolver is authoritative. Only pre-decoded local assets are
// available, and only explicit browser links or sibling sections can open.
fn package_document(
    body: &Entity<TextViewState>,
    images: &Images,
    cx: &Context<Workbench>,
) -> TextView {
    let images = images.clone();
    let owner = cx.weak_entity();
    TextView::new(body).size_full().scrollable(true).selectable(true)
        .image_source(move |url| {
            if let Some(image) = images.get(url) {
                return gpui::ImageSource::Render(image.clone());
            }
            gpui::ImageSource::from(|_: &mut Window, _: &mut gpui::App| {
                Some(Err(gpui::ImageCacheError::Asset("Package image unavailable".into())))
            })
        })
        .link(|link, _| {
            if Section::from_link(&link.url).is_some() {
                return Some(link.clone());
            }
            web_link(&link.url).map(|url| link.clone().url(url))
        })
        .link_tooltip(|url, w, cx| Tooltip::new(url.clone()).build(w, cx))
        .on_link_click(move |url, event, w, cx| {
            if matches!(event, gpui::ClickEvent::Mouse(click) if click.up.button != MouseButton::Left) {
                return;
            }
            if let Some(section)=Section::from_link(url){
                let _ = owner.update(cx,|app,cx|app.extension_section(section,w,cx));
            } else if let Some(url) = web_link(url) {
                let _ = owner.update(cx, |app, cx| app.open_page(&url, sites::From::Elsewhere, false, w, cx));
            }
        })
}

fn external_link(label: &'static str, url: String, cx: &gpui::App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let tooltip = url.clone();
    div()
        .id(label)
        .text_size(px(12.))
        .text_color(rgb(colors.link))
        .cursor_pointer()
        .link(label, cx)
        .child(say(label))
        .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
        .on_click(move |_, w, cx| sites::follow(&url, sites::From::Elsewhere, w, cx))
}

fn action(label: impl Into<SharedString>, cx: &gpui::App) -> Stateful<Div> {
    let label = label.into();
    let colors = theme::extension_button(cx, matches!(&*label, "Install" | "Update"));
    row()
        .id(label.clone())
        .named(Role::Button, label.clone())
        .h(px(25.))
        .px(px(14.))
        .rounded(px(2.))
        .justify_center()
        .text_size(px(12.))
        .filled(colors)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(colors.button_hover)))
        .child(translated(label))
}

pub(super) fn extension_logo(page: &ExtensionPage, size: f32, tint: u32) -> gpui::AnyElement {
    match page.icon() {
        Some(image) => gpui::img(image)
            .size(px(size))
            .flex_shrink_0()
            .into_any_element(),
        None => icon(icons::EXTENSIONS, size, tint).into_any_element(),
    }
}

impl Workbench {
    fn extension_action(&self, page: &ExtensionPage, cx: &mut Context<Self>) -> gpui::AnyElement {
        let colors = theme::palette(cx);
        let listing = page.listing.clone();
        if let Some(path) = self.installed_package(&listing.id).cloned() {
            if self
                .gallery
                .installing
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(&listing.id))
            {
                return div()
                    .text_color(rgb(colors.dim))
                    .child("Checking package…")
                    .into_any_element();
            }
            let mut actions = row().gap(px(8.)).flex_wrap();
            if self.gallery.installing.is_none() {
                let id = listing.id.clone();
                let other = self.other_side_action(&id, cx);
                let scope = self.gallery.profile.scope();
                let label = if self.explicitly_disabled(&id) {
                    "Enable"
                } else {
                    "Disable"
                };
                actions = actions.child(
                    action(label, cx)
                        .tooltip(move |w, cx| {
                            Tooltip::new(format!("{label} for {scope}")).build(w, cx)
                        })
                        .tooltip_show_delay(tip_delay::delay())
                        .on_click(
                            cx.listener(move |app, _, w, cx| app.request_enablement(&id, w, cx)),
                        ),
                );
                if page.local && !listing.version.is_empty() {
                    actions = actions.child(
                        action("Check for Updates", cx)
                            .tooltip(|w, cx| {
                                Tooltip::new("Check this extension ID on Open VSX").build(w, cx)
                            })
                            .tooltip_show_delay(tip_delay::delay())
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.check_update(listing.id.clone(), listing.version.clone(), w, cx)
                            })),
                    );
                } else if !page.local && self.can_update(&listing) {
                    actions = actions.child(action("Update", cx).on_click(cx.listener(
                        move |app, _, w, cx| app.install_listing(listing.clone(), w, cx),
                    )));
                }
                actions = actions.children(other);
            }
            return actions
                .child(action("Uninstall", cx).on_click(
                    cx.listener(move |app, _, w, cx| app.uninstall_vsix(path.clone(), w, cx)),
                ))
                .into_any_element();
        }
        if self.far_version(&listing.id).is_some() {
            return self.far_extension_action(page, cx);
        }
        if (self.is_bundled(&listing.id) || self.turns_there(&listing.id))
            && self.gallery.installing.is_none()
        {
            let id = listing.id.clone();
            let label = if self.explicitly_disabled(&id) {
                "Enable"
            } else {
                "Disable"
            };
            let state = self.disabled_reason(&id).unwrap_or(say("Built-in").into());
            return row()
                .gap(px(8.))
                .child(
                    action(label, cx).on_click(
                        cx.listener(move |app, _, w, cx| app.request_enablement(&id, w, cx)),
                    ),
                )
                .child(div().text_color(rgb(colors.dim)).child(state))
                .into_any_element();
        }
        if self.is_loaded(&listing.id) || page.local {
            let far = self.local_info(&listing.id).and_then(|ext| ext.far);
            let label = if self.is_builtin(&listing.id) || far.is_some_and(|far| far.builtin) {
                say("Built-in")
            } else if self.is_loaded(&listing.id) {
                "Loaded for this session"
            } else {
                say("Uninstalled")
            };
            return div()
                .text_color(rgb(colors.dim))
                .child(label)
                .into_any_element();
        }
        if self.gallery.installing.as_deref() == Some(&listing.id) {
            return div()
                .text_color(rgb(colors.link))
                .child(say("Installing…"))
                .into_any_element();
        }
        if self.refusal(&listing.id).is_some() {
            return div()
                .text_color(rgb(colors.dim))
                .child("Not Allowed")
                .into_any_element();
        }
        action("Install", cx)
            .when(self.gallery.installing.is_some(), |s| {
                s.opacity(0.5).cursor_default()
            })
            .when(self.gallery.installing.is_none(), |s| {
                s.on_click(cx.listener(move |app, _, w, cx| {
                    app.install_listing(listing.clone(), w, cx);
                }))
            })
            .into_any_element()
    }

    pub(super) fn extension_view(&self, page: &ExtensionPage, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let item = &page.listing;
        let publisher = item.id.split_once('.').map_or(&*item.id, |parts| parts.0);
        let metadata = match &page.state {
            PageState::Ready { metadata, .. } => Some(metadata),
            _ => None,
        };
        let logo = extension_logo(page, 80., colors.dim);
        let mut summary = row()
            .gap(px(12.))
            .text_size(px(13.))
            .text_color(rgb(colors.dim))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(colors.editor_text))
                    .child(publisher.to_owned()),
            );
        if !page.local {
            summary = summary.child(
                row()
                    .gap(px(4.))
                    .flex_shrink_0()
                    .child(icon(gallery::DOWNLOAD, 14., colors.dim))
                    .child(gallery::downloads(item.downloads)),
            );
        }
        if let Some(rating) = metadata.and_then(|m| m.rating) {
            let star = "extensionIcon.starForeground";
            let star = theme::color(cx, star, colors.editor, colors.modified);
            summary = summary.child(
                row()
                    .gap(px(4.))
                    .flex_shrink_0()
                    .child(div().text_color(rgb(star)).child("★"))
                    .child(format!("{rating:.1}")),
            );
        }
        let version = if metadata.is_some_and(|m| m.pre_release) {
            format!("v{} · Pre-release", item.version)
        } else {
            format!("v{}", item.version)
        };
        let id = item.id.clone();
        let mut controls = row().gap(px(12.)).flex_wrap().mt(px(5.));
        if let Some(view) = self
            .secondary
            .views
            .iter()
            .chain(self.view_locations.promoted())
            .find(|v| v.extension_id.eq_ignore_ascii_case(&item.id))
        {
            let id = view.view_id.clone();
            controls =
                controls.child(action("Open in Side Bar", cx).on_click(
                    cx.listener(move |app, _, w, cx| app.present_view(&id, false, w, cx)),
                ));
        }
        controls = controls.child(self.extension_action(page, cx));
        for (command, title) in BUTTONS {
            if self.release_available(command, &item.id) {
                let id = item.id.clone();
                let button = row();
                #[cfg(feature = "smoke")]
                let button = measure_button(button, title.into(), cx);
                controls = controls.child(button.child(action(title, cx).on_click(cx.listener(
                    move |app, _, w, cx| {
                        app.release_command(command, &id, w, cx);
                    },
                ))));
            }
        }
        if self.can_choose_updates(&item.id) {
            let own = item.id.clone();
            let on = self.updates_itself(&own);
            let toggle = cx.listener(move |app, _, w, cx| {
                app.release_command(auto::TOGGLE, &own, w, cx);
            });
            controls = controls.child(choice("Auto Update", on, colors).on_click(toggle));
        }
        if !self.disable_extensions
            && self.gallery.installing.is_none()
            && (self.is_anywhere(&item.id) || (!page.local && !self.is_loaded(&item.id)))
        {
            let listing = item.clone();
            let local = page.local;
            controls = controls.child(
                action("Install Another Version…", cx)
                    .tooltip(|w, cx| {
                        Tooltip::new(
                            "Look up this extension ID on Open VSX and select a compatible version",
                        )
                        .build(w, cx)
                    })
                    .tooltip_show_delay(tip_delay::delay())
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.extension_versions(listing.clone(), local, w, cx);
                    })),
            );
            if self.is_installed(&item.id)
                && !self.gallery.review_profile
                && self
                    .local_info(&item.id)
                    .is_some_and(|e| e.root >= self.extension_paths.len())
            {
                let extension = item.id.clone();
                controls = controls.child(
                    action("Restore Cached Version…", cx)
                        .tooltip(|w, cx| Tooltip::new(
                            "Review previously replaced VSIX files in this installation without contacting a registry"
                        ).build(w, cx)).tooltip_show_delay(tip_delay::delay())
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.rollback_extension(&extension, local, w, cx);
                        })),
                );
            }
        }
        controls = controls.child(
            div()
                .id("copy-extension-id")
                .cursor_pointer()
                .text_color(rgb(colors.link))
                .text_size(px(12.))
                .link("Copy ID", cx)
                .child("Copy ID")
                .tooltip(move |w, cx| Tooltip::new(id.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener({
                    let id = item.id.clone();
                    move |app, _, _, cx| {
                        crate::workbench::clipboard::put(
                            gpui::ClipboardItem::new_string(id.clone()),
                            cx,
                        );
                        app.message("info", "Extension ID copied.", cx);
                    }
                })),
        );
        let gear = self.product_icons.get("gear", icons::SETTINGS_GEAR);
        let menu = item.id.clone();
        controls = controls.child(
            tool_button("manage-page-extension", "Manage", cx)
                .child(icon(gear, 16., colors.text))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    app.extension_menu(&menu, true, event.position(), w, cx);
                })),
        );
        if self.is_deprecated(&item.id) {
            controls = controls.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme::named(
                        cx,
                        "editorWarning.foreground",
                        colors.editor,
                    )))
                    .child("Open VSX says that nobody maintains it any more."),
            );
        }
        if self.is_anywhere(&item.id) {
            controls = controls.child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(self.short_reason(&item.id).unwrap_or_else(|| {
                        if !self.is_installed(&item.id) {
                            return format!("Installed on {}", self.far_place());
                        }
                        if self.is_everywhere(&item.id) {
                            return "Installed for all profiles".into();
                        }
                        self.gallery.profile.name().map_or_else(
                            || "Installed for workspace".into(),
                            |name| format!("Installed in {name}"),
                        )
                    })),
            );
        }
        let header = row()
            .flex_shrink_0()
            .items_start()
            .px(px(26.))
            .pt(px(23.))
            .pb(px(13.))
            .gap(px(22.))
            .child(logo)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(25.))
                                    .line_height(px(32.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.display_name.clone()),
                            )
                            .when(!item.version.is_empty(), |s| {
                                s.child(div().text_color(rgb(colors.dim)).truncate().child(version))
                            }),
                    )
                    .child(summary)
                    .when(!item.description.is_empty(), |s| {
                        s.child(
                            div()
                                .line_clamp(3)
                                .text_size(px(14.))
                                .child(item.description.clone()),
                        )
                    })
                    .child(controls)
                    .children(self.restriction_note(&item.id, cx))
                    .children(self.refusal_note(&item.id, cx)),
            );
        let mut tabs = row()
            .id("extension-navigation")
            .named(Role::TabList, "Parts of the Page")
            .overflow_x_scroll()
            .flex_shrink_0()
            .h(px(36.))
            .px(px(26.))
            .gap(px(19.))
            .border_b_1()
            .border_color(rgb(colors.border));
        let has = |list: fn(&Details) -> &Vec<String>| {
            metadata.is_some_and(|metadata| !list(metadata).is_empty())
        };
        let tab = |section, label| Some((section, label));
        let named = |part: &str, usual| {
            theme::color(cx, &format!("panelTitle.{part}"), colors.editor, usual)
        };
        let on = named("activeForeground", colors.editor_text);
        let off = named("inactiveForeground", colors.dim);
        let under = theme::line(cx, "panelTitle.activeBorder");
        for (section, label) in [
            tab(Section::Details, say("Details")),
            tab(Section::Info, "Extension Info"),
            tab(Section::Features, say("Features")),
            tab(Section::Changelog, say("Changelog")),
            tab(Section::Dependencies, say("Dependencies"))
                .filter(|_| has(|own| &own.dependencies)),
            tab(Section::Pack, say("Extension Pack")).filter(|_| has(|own| &own.members)),
        ]
        .into_iter()
        .flatten()
        {
            let active = page.section == section;
            let button = row();
            #[cfg(feature = "smoke")]
            let button = measure_button(button, label.into(), cx);
            tabs = tabs.child(
                button
                    .id(label)
                    .tab(label, active)
                    .h_full()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(rgb(if active { on } else { off }))
                    .when(active, |s| s.border_b_1().border_color(under))
                    .hover(|s| s.text_color(rgb(on)))
                    .child(label)
                    .flex_shrink_0()
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.extension_section(section, w, cx)),
                    ),
            );
        }
        tabs = tabs.child(spacer());
        if let Some(url) = metadata.and_then(|m| m.repository.clone()) {
            tabs = tabs.child(external_link("Repository ↗", url, cx));
        }
        if !page.local
            && let Some((publisher, name)) = item.id.split_once('.')
        {
            tabs = tabs.child(external_link(
                "Open VSX ↗",
                format!("https://open-vsx.org/extension/{publisher}/{name}"),
                cx,
            ));
        }
        let mut content = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .px(px(26.))
            .pt(px(18.))
            .pb(px(12.))
            .text_size(px(14.))
            .line_height(px(22.));
        let retry =
            || action("Retry", cx).on_click(cx.listener(|app, _, w, cx| app.reload_preview(w, cx)));
        content = match &page.state {
            PageState::Loading { .. } => content
                .text_color(rgb(colors.dim))
                .child("Loading extension details…"),
            PageState::Failed(error) => content.child(
                col()
                    .items_start()
                    .gap(px(12.))
                    .child(error.clone())
                    .child(retry()),
            ),
            PageState::Ready {
                metadata,
                readme,
                images,
                changelog,
                ..
            } => {
                if page.section == Section::Info {
                    content.child(self.extension_info(page, metadata, colors))
                } else if page.section == Section::Features {
                    content.child(self.extension_features(page, cx))
                } else if page.section == Section::Dependencies {
                    content.child(self.related_extensions(&metadata.dependencies, false, cx))
                } else if page.section == Section::Pack {
                    content.child(self.related_extensions(&metadata.members, true, cx))
                } else if page.section == Section::Changelog {
                    match changelog {
                        Changelog::Ready { body, images } => {
                            content.child(package_document(body, images, cx))
                        }
                        Changelog::Unloaded | Changelog::Loading { .. } => content
                            .text_color(rgb(colors.dim))
                            .child("Loading changelog…"),
                        Changelog::Missing => content
                            .text_color(rgb(colors.dim))
                            .child("No changelog is available for this version."),
                        Changelog::Failed(error) => content.child(
                            col().items_start().gap(px(12.)).child(error.clone()).child(
                                action("Retry", cx).on_click(cx.listener(|app, _, w, cx| {
                                    app.extension_section(Section::Changelog, w, cx)
                                })),
                            ),
                        ),
                    }
                } else if let Some(readme) = readme {
                    content.child(package_document(readme, images, cx))
                } else if let Some(error) = &metadata.readme_error {
                    content.child(
                        col()
                            .items_start()
                            .gap(px(12.))
                            .child(format!("README unavailable. {error}"))
                            .child(retry()),
                    )
                } else {
                    content.child(self.extension_info(page, metadata, colors))
                }
            }
        };
        // The widget lies over the text only.
        let content = col()
            .relative()
            .flex_1()
            .min_h_0()
            .child(content)
            .children(self.details_find(page, cx));
        col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .text_color(rgb(colors.editor_text))
            .child(header)
            .child(tabs)
            .child(content)
    }

    fn extension_info(
        &self,
        page: &ExtensionPage,
        metadata: &Details,
        colors: theme::Palette,
    ) -> Stateful<Div> {
        let item = &page.listing;
        let source = if page.local {
            "Local package"
        } else {
            "Open VSX"
        };
        let mut info = div().id("extension-info").size_full().overflow_y_scroll();
        let runtime = self.extension_runtime.get(&item.id.to_ascii_lowercase());
        if page.section == Section::Details {
            info = info.child(
                div()
                    .mb(px(14.))
                    .text_color(rgb(colors.dim))
                    .child("This extension has no README."),
            );
        }
        for (key, value) in [
            (say("Identifier"), Some(item.id.clone())),
            (say("Version"), Some(item.version.clone())),
            (say("Source"), Some(source.to_owned())),
            (
                "Runtime",
                runtime.map(|r| r.status.clone()).or_else(|| {
                    self.is_loaded(&item.id)
                        .then(|| "Not yet activated".to_owned())
                }),
            ),
            (
                "Activated by",
                runtime
                    .and_then(|r| r.event.clone())
                    .filter(|s| !s.is_empty()),
            ),
            (
                say("Activation time"),
                runtime.and_then(|r| r.total).map(|ms| format!("{ms} ms")),
            ),
            (
                "Runtime errors",
                runtime
                    .filter(|r| r.errors > 0)
                    .map(|r| r.errors.to_string()),
            ),
            (
                "Last updated",
                metadata
                    .updated
                    .as_deref()
                    .map(|s| s.split('T').next().unwrap_or(s).to_owned()),
            ),
            (
                "Downloads",
                (!page.local).then(|| item.downloads.to_string()),
            ),
            (say("License"), metadata.license.clone()),
            ("VS Code engine", metadata.engines.clone()),
            (
                say("Categories"),
                (!metadata.categories.is_empty()).then(|| metadata.categories.join(", ")),
            ),
        ] {
            if let Some(value) = value {
                info = info.child(
                    row()
                        .items_start()
                        .py(px(6.))
                        .gap(px(15.))
                        .border_b_1()
                        .border_color(rgb(colors.border))
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(124.))
                                .text_color(rgb(colors.dim))
                                .child(key),
                        )
                        .child(div().min_w_0().flex_1().child(value)),
                );
            }
        }
        info
    }
}
