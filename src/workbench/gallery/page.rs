//! What the page of an extension offers besides its installation: its
//! themes, its settings and shortcuts, and the other kind of version.
use super::*;
use file_icons::Kind;
use registry::versions;

pub(in crate::workbench) const COLORS: &str = "workbench.extensions.action.setColorTheme";
pub(in crate::workbench) const ICONS: &str = "workbench.extensions.action.setFileIconTheme";
pub(in crate::workbench) const PRODUCT_ICONS: &str =
    "workbench.extensions.action.setProductIconTheme";
pub(in crate::workbench) const SETTINGS: &str = "workbench.extensions.action.configure";
pub(in crate::workbench) const KEYS: &str = "workbench.extensions.action.configureKeybindings";
pub(in crate::workbench) const PREVIEW: &str = "workbench.extensions.action.showPreReleaseVersion";
pub(in crate::workbench) const RELEASE: &str = "workbench.extensions.action.showReleasedVersion";

pub(in crate::workbench) const LANGUAGE: &str = "workbench.extensions.action.setDisplayLanguage";
pub(in crate::workbench) const NO_LANGUAGE: &str = "workbench.extensions.action.clearLanguage";

/// They have buttons on the page.
pub(in crate::workbench) const BUTTONS: [(&str, &str); 7] = [
    (COLORS, "Set Color Theme"),
    (ICONS, "Set File Icon Theme"),
    (PRODUCT_ICONS, "Set Product Icon Theme"),
    (LANGUAGE, "Set Display Language"),
    (NO_LANGUAGE, "Clear Display Language"),
    (releases::TO_PREVIEW, "Switch to Pre-Release Version"),
    (releases::TO_RELEASE, "Switch to Release Version"),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        COLORS
            | ICONS
            | PRODUCT_ICONS
            | SETTINGS
            | KEYS
            | PREVIEW
            | RELEASE
            | LANGUAGE
            | NO_LANGUAGE
    )
}

impl Workbench {
    /// Whether the open page shows a pre-release of this extension.
    pub(super) fn page_with_preview(&self, id: &str) -> Option<bool> {
        let Some(Tab::Extension(page)) = self.tabs.get(self.active) else {
            return None;
        };
        page.listing
            .id
            .eq_ignore_ascii_case(id)
            .then(|| page.pre_release())
    }

    pub(super) fn page_knows_previews(&self) -> bool {
        matches!(self.tabs.get(self.active), Some(Tab::Extension(page)) if page.previews())
    }

    pub(super) fn page_available(&self, command: &str, id: &str) -> bool {
        // What is off adds nothing to the lists.
        let runs =
            self.is_loaded(id) || (self.is_builtin(id) && self.disabled_reason(id).is_none());
        let info = self.local_info(id).filter(|_| runs);
        let has =
            |name: &str| info.is_some_and(|ext| ext.contributes.iter().any(|own| own == name));
        match command {
            COLORS => {
                let mut themes = self.themes.iter();
                runs && themes.any(|theme| theme.source.eq_ignore_ascii_case(id))
            }
            ICONS => has("iconThemes"),
            PRODUCT_ICONS => has("productIconThemes"),
            LANGUAGE | NO_LANGUAGE => {
                let pack = self.language_of_pack(id);
                pack.is_some_and(|(_, spoken)| spoken == (command == NO_LANGUAGE))
            }
            SETTINGS => has("configuration"),
            KEYS => has("keybindings"),
            PREVIEW => {
                self.page_with_preview(id) == Some(false)
                    && (self.has_previews(id) || self.page_knows_previews())
            }
            RELEASE => self.page_with_preview(id) == Some(true),
            _ => false,
        }
    }

    /// Run a command about this extension. False if there is nothing to do.
    pub(super) fn extension_page_command(
        &mut self,
        command: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.page_available(command, id) {
            return false;
        }
        match command {
            COLORS => self.pick_theme_of(id, w, cx),
            ICONS => self.pick_icon_theme_of(Kind::File, id, w, cx),
            PRODUCT_ICONS => self.pick_icon_theme_of(Kind::Product, id, w, cx),
            LANGUAGE | NO_LANGUAGE => {
                let pack = self.language_of_pack(id).filter(|(_, spoken)| !spoken);
                self.switch_language(pack.map(|(locale, _)| locale), w, cx);
            }
            SETTINGS => self.show_settings(Some(&format!("@ext:{id}")), w, cx),
            KEYS => self.show_shortcuts_of(id, w, cx),
            _ => self.show_channel(id, command == PREVIEW, w, cx),
        }
        true
    }

    /// Open the page of the newest release or pre-release.
    fn show_channel(&mut self, id: &str, previews: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Extension(page)) = self.tabs.get(self.active) else {
            return;
        };
        let mut item = self.listing(id).unwrap_or(&page.listing).clone();
        let own = id.to_owned();
        let find = cx.background_spawn(async move { versions::latest(&own, previews) });
        self.gallery.channel_lookup = Some(cx.spawn_in(w, async move |this, cx| {
            let found = find.await;
            let _ = this.update_here(cx, |app, w, cx| {
                // Somebody might have gone on to something else.
                if app.page_with_preview(&item.id) != Some(!previews) {
                    return;
                }
                match found.map(|found| found.filter(|own| own.is_preview() == previews)) {
                    Ok(Some(choice)) => {
                        item.version = choice.version.to_string();
                        item.pre_release = previews;
                        app.preview_listing(item, w, cx);
                    }
                    Ok(None) => {
                        let kind = if previews { "pre-release" } else { "release" };
                        let text =
                            format!("Open VSX has no {kind} of {} for this editor.", item.id);
                        app.message("info", text, cx);
                    }
                    Err(error) => {
                        let text = format!("Could not look up the versions. {error:#}");
                        app.message("error", text, cx);
                    }
                }
            });
        }));
    }
}
