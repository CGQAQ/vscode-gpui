//! The developer tools of a tab for an extension or for the debugger. The
//! extension host speaks with them. It has a number for each connection.
use super::*;
use crate::webview::Tools;

/// The connections to a page. They end with it.
#[derive(Default)]
pub(super) struct Lines {
    /// The user let somebody have them.
    pub granted: bool,
    open: BTreeMap<u64, Tools>,
}

impl Workbench {
    pub(super) fn open_tools(&mut self, id: &str, line: u64, cx: &mut Context<Self>) -> Result<()> {
        let sender = self.host.as_ref().map(|host| host.sender.clone());
        let page = self.browser_page_mut(id).context("Browser tab closed")?;
        ensure!(page.tools.granted, "Nobody may use this browser tab");
        let (said, hears) = async_channel::unbounded();
        page.tools.open.insert(line, page.browser.tools(said)?);
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            loop {
                let message = hears.recv().await.ok();
                let ended = message.is_none();
                let news = json!({"type": "browserTools", "line": line, "message": message});
                let goes_on = this.update(cx, |app, _| {
                    let host = app.host.as_ref().zip(sender.as_ref());
                    let same = host.is_some_and(|(host, sender)| host.sender.same_channel(sender));
                    if same {
                        app.send(news);
                    }
                    if ended && let Some(page) = app.browser_page_mut(&id).filter(|_| same) {
                        page.tools.open.remove(&line);
                    }
                    same && !ended
                });
                if !goes_on.unwrap_or_default() {
                    return;
                }
            }
        })
        .detach();
        Ok(())
    }

    /// A message for a page. Without one, the connection ends.
    pub(in crate::workbench) fn use_tools(&mut self, line: u64, message: Option<Value>) {
        for tab in &mut self.tabs {
            if let Tab::Browser(page) = tab
                && let Some(tools) = page.tools.open.get(&line)
            {
                match message {
                    Some(message) => tools.send(message),
                    None => drop(page.tools.open.remove(&line)),
                }
                return;
            }
        }
    }

    /// The extension host has gone. A page that stood still goes on.
    pub(in crate::workbench) fn end_tools(&mut self) {
        for tab in &mut self.tabs {
            if let Tab::Browser(page) = tab {
                page.tools = Lines::default();
            }
        }
    }
}
