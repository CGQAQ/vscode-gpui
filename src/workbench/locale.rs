//! The language of the app. It comes from an installed language pack, and all
//! windows share it. The extension host reads the same choice.
use super::*;
use crate::{document, host::PickItem, jsonc};
use anyhow::{Context as _, ensure};
use gpui::{App, WeakEntity};
use notices::{
    model::{Act, Button, Level, Notice},
    text::Text,
};
use std::sync::Mutex;

mod packs;
mod parts;
mod words;

pub(crate) use parts::{Ask, Input, NativeMenu, Textarea, Tooltip, text_menu, translated};
pub(crate) use words::{foreign, menu, phrase, say};

pub(super) const CHOOSE: &str = "workbench.action.configureLocale";
pub(super) const CLEAR: &str = "workbench.action.clearLocalePreference";
/// Environment variable with a language for this start only.
const FORCED: &str = "CODE_GPUI_LOCALE";
const ENGLISH: &str = "en";

/// The language that the texts have now.
static CURRENT: Mutex<Option<String>> = Mutex::new(None);

fn current() -> String {
    let current = CURRENT.lock().unwrap_or_else(|error| error.into_inner());
    current.clone().unwrap_or_else(|| ENGLISH.to_owned())
}

/// The file with the choice has the name that it has in VS Code.
fn file() -> anyhow::Result<PathBuf> {
    let path = settings::profile()?.join("argv.json");
    ensure!(!path.is_symlink(), "The file is a symbolic link");
    Ok(path)
}

/// The language that the user chose.
fn chosen() -> Option<String> {
    let choices = jsonc::read(&file().ok()?, Value::Null).ok()?;
    packs::tag(choices["locale"].as_str()?)
}

fn choose(locale: Option<&str>) -> anyhow::Result<()> {
    let path = file()?;
    if !path.try_exists()? {
        let Some(locale) = locale else { return Ok(()) };
        std::fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
        let text = format!("{{\n\t// The language of the app\n\t\"locale\": {locale:?}\n}}\n");
        document::save(&path, &text, &Default::default(), true)?;
        return Ok(());
    }
    let saved = document::read(&path)?;
    let text = match locale {
        Some(locale) => settings::updated(&saved.text, "locale", &json!(locale))?,
        None => settings::without(&saved.text, "locale")?,
    };
    document::save(&path, &text, &saved, false)?;
    Ok(())
}

/// The language for an extension host, if it is not the one of the system.
pub(crate) fn for_host() -> Option<String> {
    chosen().filter(|_| std::env::var_os(FORCED).is_none())
}

/// The language that the system has.
fn of_system() -> Option<String> {
    let named = std::env::var("LANG").ok().filter(|name| !name.is_empty());
    named
        .or_else(system::language)
        .as_deref()
        .and_then(packs::tag)
}

fn wanted() -> String {
    let forced = std::env::var(FORCED).ok();
    let forced = forced.as_deref().and_then(packs::tag);
    let wanted = forced.or_else(chosen).or_else(of_system);
    wanted.unwrap_or_else(|| ENGLISH.to_owned())
}

mod system {
    #[cfg(windows)]
    pub fn language() -> Option<String> {
        use windows::Win32::System::Registry as reg;
        let mut text = [0u16; 86];
        let mut size = size_of_val(&text) as u32;
        // SAFETY: The size is the one of the buffer, in bytes.
        let found = unsafe {
            reg::RegGetValueW(
                reg::HKEY_CURRENT_USER,
                windows::core::w!(r"Control Panel\International"),
                windows::core::w!("LocaleName"),
                reg::RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        let end = text.iter().position(|letter| *letter == 0)?;
        found
            .is_ok()
            .then(|| String::from_utf16_lossy(&text[..end]))
    }

    #[cfg(target_os = "macos")]
    pub fn language() -> Option<String> {
        let mut command = std::process::Command::new("/usr/bin/defaults");
        let found = command.args(["read", "-g", "AppleLocale"]).output().ok()?;
        String::from_utf8(found.stdout).ok()
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn language() -> Option<String> {
        None
    }
}

/// Uses the words of a language. Without a pack for it they are English.
fn speak(locale: &str, packs: &[packs::Pack], cx: &mut App) -> anyhow::Result<()> {
    let pack = packs::best(packs, locale).filter(|_| locale != ENGLISH);
    let words = match pack {
        Some(pack) => {
            let titles = COMMANDS.iter().map(|(_, title, _)| *title);
            Some(words::Words::new(&pack.contents()?, titles))
        }
        None => None,
    };
    words::speak(words);
    let name = pack.map(|pack| pack.locale.clone());
    *CURRENT.lock().unwrap_or_else(|error| error.into_inner()) = name;
    cx.set_menus(main_menu::menus(cfg!(target_os = "macos")));
    Ok(())
}

impl Workbench {
    fn language_packs(&self) -> Vec<packs::Pack> {
        if self.disable_extensions {
            return vec![];
        }
        let allowed = &crate::installed::policy::current().allowed;
        let installed = self.installed.iter();
        let installed = installed.filter(|package| allowed.refusal_of(package).is_none());
        packs::find(self.extension_paths.iter().chain(installed))
    }

    /// The language of a pack, and whether the app speaks it.
    pub(super) fn language_of_pack(&self, id: &str) -> Option<(String, bool)> {
        let info = self.local_info(id)?;
        let has = info.contributes.iter().any(|name| name == "localizations");
        if !has
            || self.disable_extensions
            || self
                .gallery
                .rules
                .refused
                .contains_key(&info.id.to_ascii_lowercase())
        {
            return None;
        }
        let packages = self.extension_paths.iter().chain(&self.installed);
        let locale = packs::language(id, packages)?;
        let spoken = locale == current();
        Some((locale, spoken))
    }

    /// Before the first window appears, and before its extensions start.
    pub(super) fn start_language(&mut self, cx: &mut Context<Self>) {
        let wanted = wanted();
        if words::foreign() || wanted == ENGLISH || wanted.starts_with("en-") {
            return;
        }
        let packs = self.language_packs();
        if packs::best(&packs, &wanted).is_some()
            && let Err(error) = speak(&wanted, &packs, cx)
        {
            let text = format!("Could not use the language pack. {error:#}");
            self.message("error", text, cx);
        }
        self.reload_menus();
    }

    pub(super) fn locale_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == CLEAR {
            self.switch_language(None, w, cx);
        } else {
            self.choose_language(w, cx);
        }
    }

    fn choose_language(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut names: Vec<_> = (self.language_packs().into_iter())
            .map(|pack| (pack.name, pack.locale))
            .collect();
        names.push(("English".to_owned(), ENGLISH.to_owned()));
        names.sort();
        let now = current();
        let mut items: Vec<_> = (names.iter().enumerate())
            .map(|(handle, (name, locale))| {
                let mark = match *locale == now {
                    true => say(" (Current)"),
                    false => "",
                };
                PickItem {
                    handle,
                    label: name.clone(),
                    description: Some(format!("({locale}){mark}")),
                    group: (handle == 0).then(|| say("Installed").to_owned()),
                    ..Default::default()
                }
            })
            .collect();
        items.push(PickItem {
            handle: names.len(),
            label: "Find Language Packs in Extensions…".to_owned(),
            group: Some(say("Available").to_owned()),
            always_show: true,
            ..Default::default()
        });
        let (answer, choice) = async_channel::bounded(1);
        let mut input = quick_input::State::new(Default::default());
        input.answer = Some(answer);
        let picker = Picker::Extension {
            request_id: 0,
            title: None,
            placeholder: Some(say("Select Display Language").to_owned()),
            items: Some(items),
            checked: None,
            input: Box::new(input),
        };
        self.open_extension_input(picker, Some(String::new()), w, cx);
        cx.spawn(async move |app, cx| {
            // Escape closes the channel.
            let row = choice.recv().await.ok().and_then(|value| value[0].as_u64());
            let Some(row) = row else { return };
            let _ = app.update_here(cx, |app, w, cx| match names.get(row as usize) {
                Some((_, locale)) => app.switch_language(Some(locale.clone()), w, cx),
                None => app.search_for_extensions("@category:\"language packs\"", w, cx),
            });
        })
        .detach();
    }

    /// Asks, because extensions have to start again.
    pub(super) fn switch_language(
        &mut self,
        locale: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let packs = self.language_packs();
        let next = locale.clone().or_else(of_system).unwrap_or_default();
        let pack = packs::best(&packs, &next);
        let next = pack.map_or(ENGLISH, |pack| pack.locale.as_str()).to_owned();
        if next == current() {
            // The choice can still be a new one.
            self.keep_language(locale.as_deref(), cx);
            return;
        }
        let name = pack.map_or("English", |pack| pack.name.as_str());
        let question = format!("Change the display language to {name}?");
        let detail =
            "The extensions of all windows start again. They close their panels and terminals.";
        let answers = ["Change Language", "Cancel"];
        let answer = w.ask(PromptLevel::Info, &question, Some(detail), &answers, cx);
        cx.spawn(async move |app, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let changed = app.update(cx, |app, cx| {
                if !app.keep_language(locale.as_deref(), cx) {
                    return false;
                }
                let spoken = speak(&next, &packs, cx);
                if let Err(error) = &spoken {
                    let text = format!("Could not use the language pack. {error:#}");
                    app.message("error", text, cx);
                }
                spoken.is_ok()
            });
            if matches!(changed, Ok(true)) {
                cx.update(|cx| {
                    for app in sites::homes(cx) {
                        greet(&app, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn keep_language(&mut self, locale: Option<&str>, cx: &mut Context<Self>) -> bool {
        let kept = choose(locale);
        if let Err(error) = &kept {
            let text = format!("Could not save the display language. {error:#}");
            self.message("error", text, cx);
        }
        kept.is_ok()
    }

    /// Offers the language of a pack that has just been installed.
    pub(super) fn offer_language(&mut self, before: &[PathBuf], cx: &mut Context<Self>) {
        let new = self.installed.iter().filter(|path| !before.contains(path));
        let now = current();
        let found = packs::find(new).into_iter().find(|pack| pack.locale != now);
        let Some(pack) = found else { return };
        let text = format!(
            "Would you like to change the display language of Code GPUI to {}?",
            pack.name
        );
        let button = Button {
            label: "Change Language".into(),
            act: Act::Speak(pack.locale),
        };
        let notice = Notice::new(Level::Info, Text::plain(text));
        self.post(notice.with_buttons(vec![button]), cx);
    }
}

/// Shows a window in the new language.
fn greet(app: &WeakEntity<Workbench>, cx: &mut App) {
    let _ = app.update_here(cx, |app, w, cx| {
        app.reload_menus();
        if app.host.is_some() {
            app.start_host(w, cx);
        }
        app.title(w);
        cx.notify();
        w.refresh();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_has_a_language_that_can_be_read() {
        if cfg!(windows) {
            assert!(system::language().as_deref().and_then(packs::tag).is_some());
        }
    }
}
