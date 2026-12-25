//! Links that lead out of the app. A page opens in the browser at once if its
//! site is trusted, else after a question that shows where it goes.
use super::*;
use crate::host::Preference;
use gpui::{App, Global, WeakEntity, WindowId};
use gpui_kit::component::input::Rope;
use std::collections::HashMap;
use url::Url;

mod list;
mod programs;
mod rules;

pub(super) const MANAGE: &str = "workbench.action.manageTrustedDomain";
pub(super) const LOG: &str = "workbench.action.showWindowLog";
pub(super) const TOOLS: &str = "workbench.action.webview.openDeveloperTools";
const ASK_ALWAYS: &str = "workbench.trustedDomains.promptInTrustedWorkspace";

pub(super) const QUESTION: &str = "Do you want Code GPUI to open the external website?";
const ANSWERS: [&str; 4] = ["Open", "Copy", "Configure Trusted Domains", "Cancel"];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, MANAGE | LOG | TOOLS)
}

/// Where a link was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum From {
    /// In a file, an output or a page of an extension. Who trusts the folder
    /// trusts its links.
    Workspace,
    Elsewhere,
    /// An extension opens it on its own. The link can be for any program, and a
    /// question names that one.
    Extension,
    /// Typed by the user, who knows where it goes.
    User,
}

pub(super) fn preferences() -> [Preference; 1] {
    [
        Preference {
            key: ASK_ALWAYS.into(),
            title: "Workbench · Trusted Domains: Prompt In Trusted Workspace".into(),
            help: "Ask before links of files, outputs and pages of extensions open a website that is not trusted, even though you trust the folder.".into(),
            kind: "boolean".into(),
            scope: "application".into(),
            default: json!(false),
            ..Default::default()
        },
    ]
}

/// The workbench that a window belongs to, for links in what it draws.
#[derive(Default)]
struct Homes(HashMap<WindowId, WeakEntity<Workbench>>);
impl Global for Homes {}

pub(super) fn settle(app: WeakEntity<Workbench>, w: &Window, cx: &mut App) {
    let homes = &mut cx.default_global::<Homes>().0;
    homes.retain(|_, app| app.upgrade().is_some());
    homes.insert(w.window_handle().window_id(), app);
}

/// The workbenches of all windows.
pub(super) fn homes(cx: &App) -> Vec<WeakEntity<Workbench>> {
    let homes = cx.try_global::<Homes>().into_iter();
    let mut homes: Vec<_> = homes.flat_map(|homes| homes.0.values().cloned()).collect();
    homes.sort_by_key(|app| app.entity_id());
    // The views of a workbench can have windows of their own.
    homes.dedup_by_key(|app| app.entity_id());
    homes
}

/// Follows a link that somebody clicked, from any part of a window.
pub(crate) fn follow(link: &str, from: From, w: &mut Window, cx: &mut App) {
    let link = link.to_owned();
    // The workbench could be the one that handles the click.
    w.defer(cx, move |w, cx| {
        let id = w.window_handle().window_id();
        let homes = cx.try_global::<Homes>();
        let Some(app) = homes.and_then(|homes| homes.0.get(&id).cloned()) else {
            return;
        };
        let _ = app.update(cx, |app, cx| {
            app.open_page(&link, from, false, w, cx);
        });
    });
}

impl Workbench {
    /// Opens a page, an address for mail or what an extension wants. Tells
    /// whether it did.
    pub(super) fn visit(
        &mut self,
        link: &str,
        from: From,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(url) = rules::page(link) else {
            return match Url::parse(link) {
                Ok(url) if url.scheme() == "mailto" => {
                    self.leave_for(&url, cx);
                    Task::ready(true)
                }
                Ok(url) if from == From::Extension => self.start_for(url, w, cx),
                _ => Task::ready(false),
            };
        };
        // Another site can hide behind a name in front of an `@`.
        let plain = url.username().is_empty() && url.password().is_none();
        let known = match from {
            From::Workspace => plain && self.trust.trusted && !self.asks_always(),
            From::Elsewhere | From::Extension => false,
            From::User => true,
        };
        if known || rules::trusted(&url, &list::read()) {
            self.leave_for(&url, cx);
            return Task::ready(true);
        }
        let detail = rules::shown(&url);
        let answer = w.ask(PromptLevel::Info, QUESTION, Some(&detail), &ANSWERS, cx);
        cx.spawn(async move |app, cx| {
            match answer.await {
                Ok(0) => {}
                Ok(1) => {
                    let _ = app.update(cx, |app, cx| app.copy_text(url.into(), cx));
                    return false;
                }
                Ok(2) if trust(&app, &url, cx).await => {}
                _ => return false,
            }
            app.update(cx, |app, cx| app.leave_for(&url, cx)).is_ok()
        })
    }

    /// Lets the user decide about an address that is for another program.
    fn start_for(&mut self, url: Url, w: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let [question, detail] = programs::question(&url);
        let level = PromptLevel::Warning;
        let answer = w.ask(level, &question, Some(&detail), &programs::ANSWERS, cx);
        cx.spawn(async move |app, cx| match answer.await {
            Ok(0) => app.update(cx, |app, cx| app.leave_for(&url, cx)).is_ok(),
            Ok(1) => {
                let _ = app.update(cx, |app, cx| app.copy_text(url.into(), cx));
                false
            }
            _ => false,
        })
    }

    /// Only the user's own settings count for this one.
    fn asks_always(&self) -> bool {
        let value = self.settings.user.get(ASK_ALWAYS);
        value.and_then(Value::as_bool) == Some(true)
    }

    /// The end of the app. Nothing asks from here on.
    pub(super) fn leave_for(&mut self, url: &Url, cx: &mut Context<Self>) {
        if services::smoke_test() {
            // A desktop check must not start a real browser.
            let web = matches!(url.scheme(), "http" | "https");
            let name = self.settings.user.get(external::SETTING);
            let name = name.and_then(Value::as_str).unwrap_or_default().trim();
            let place = match web && !name.is_empty() {
                true => format!(" in {name}"),
                false => String::new(),
            };
            return self.message("info", format!("Open link{place}: {url}"), cx);
        }
        external::open(url.as_str(), cx);
    }

    pub(super) fn site_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            MANAGE => self.manage_sites(w, cx),
            LOG => self.choose_output(None, false, w, cx),
            _ => self.open_page_tools(cx),
        }
    }

    /// The list is a file, and saving it changes what is trusted.
    fn manage_sites(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let path = match list::file() {
            Ok(path) => path,
            Err(error) => {
                let text = format!("Could not open the trusted domains. {error:#}");
                return self.message("error", text, cx);
            }
        };
        if self.open_text(&path, Default::default(), w, cx)
            && let Some(doc) = self.tabs.get(self.active).and_then(Tab::text)
        {
            let text = Rope::from(doc.text.as_ref());
            let at = Pos::at(&text, list::first(&doc.text));
            self.set_selection(self.active, at, at, cx);
        }
    }

    /// The tools of the browser, for the pages of extensions in this window.
    fn open_page_tools(&mut self, cx: &mut Context<Self>) {
        let panes = self
            .views
            .iter()
            .chain(self.tabs.iter().filter_map(Tab::pane));
        let shown: Vec<_> = panes.filter(|pane| pane.panel.visible()).collect();
        if shown.is_empty() {
            let text = "No page of an extension is open.";
            return self.message("info", text.to_owned(), cx);
        }
        if services::smoke_test() {
            let text = format!("Open developer tools: {}", shown.len());
            return self.message("info", text, cx);
        }
        let results = shown.into_iter().map(|pane| pane.panel.open_tools());
        let results: Vec<_> = results.collect();
        if let Some(error) = results.into_iter().find_map(Result::err) {
            let text = format!("Could not open the developer tools. {error:#}");
            self.message("error", text, cx);
        }
    }
}

/// Lets somebody choose a rule for a page. Tells whether the page is trusted now.
async fn trust(app: &WeakEntity<Workbench>, url: &Url, cx: &mut gpui::AsyncApp) -> bool {
    let offers = rules::offers(url);
    let texts = offers.iter().map(|offer| offer.0.as_str());
    let items = (texts.chain(["Manage Trusted Domains"]).enumerate())
        .map(|(handle, label)| host::PickItem {
            handle,
            label: label.to_owned(),
            ..Default::default()
        })
        .collect();
    let (answer, choice) = async_channel::bounded(1);
    let mut input = quick_input::State::new(Default::default());
    input.answer = Some(answer);
    let picker = Picker::Extension {
        request_id: 0,
        title: None,
        placeholder: None,
        items: Some(items),
        checked: None,
        input: Box::new(input),
    };
    let shown = app.update_here(cx, |app, w, cx| {
        crate::workbench::front::bring(w, cx);
        app.open_extension_input(picker, Some(String::new()), w, cx);
    });
    if shown.is_err() {
        return false;
    }
    // Escape closes the channel.
    let row = choice.recv().await.ok().and_then(|value| value[0].as_u64());
    let Some(row) = row else { return false };
    let Some((_, rule)) = offers.get(row as usize) else {
        let _ = app.update_here(cx, |app, w, cx| app.manage_sites(w, cx));
        return false;
    };
    if let Err(error) = list::add(rule) {
        let text = format!("Could not change the trusted domains. {error:#}");
        let _ = app.update(cx, |app, cx| app.message("error", text, cx));
        return false;
    }
    rules::trusted(url, &list::read())
}
