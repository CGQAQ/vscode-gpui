//! The context menu of a page. Its elements say in `data-vscode-context` what
//! they are, and the entries of extensions follow from it.
use super::*;
use crate::webview::Clipboard;
use serde_json::Map;

pub(super) struct Request {
    id: u64,
    panel: String,
    context: Map<String, Value>,
    position: Pointer,
    _fallback: Task<()>,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct PageCommand {
    pub menu: u64,
    pub panel: String,
    pub id: String,
}

/// A workflow can't use the menus of the system.
#[cfg(feature = "smoke")]
pub(in crate::workbench) type Shown = (Pointer, Vec<(String, PageCommand)>);

const CLIPBOARD: [(&str, &str, Clipboard); 3] = [
    ("editor.action.clipboardCutAction", "Cut", Clipboard::Cut),
    ("editor.action.clipboardCopyAction", "Copy", Clipboard::Copy),
    (
        "editor.action.clipboardPasteAction",
        "Paste",
        Clipboard::Paste,
    ),
];

/// What a page can do without an answer of the extensions.
fn own_entries(context: &Map<String, Value>) -> Vec<MenuEntry> {
    let hidden = match context.get("preventDefaultContextMenuItems") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(value) => value != "" && value != 0,
    };
    (CLIPBOARD.iter().filter(|_| !hidden))
        .map(|(id, title, _)| MenuEntry {
            icon: None,
            icon_id: None,
            id: Some((*id).into()),
            title: (*title).into(),
            group: String::new(),
            order: 0.,
            visible: 1,
            enabled: 1,
            children: vec![],
            split: false,
            alt: None,
        })
        .collect()
}

impl Workbench {
    fn page(&self, id: &str) -> Option<&WebPane> {
        match self.panel_index(id) {
            // A script can ask for a menu while nobody sees the page.
            Some(ix) => self.tabs[ix].pane().filter(|_| self.groups.visible(ix)),
            None => self.views.iter().find(|view| view.id == id),
        }
    }

    pub(in crate::workbench) fn page_menu(
        &mut self,
        panel: &str,
        at: Pointer,
        context: Map<String, Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page(panel) else {
            return;
        };
        let position = page.panel.origin() + at;
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        self.send(json!({"type":"pageMenu","id":id,"panel":panel,"context":context}));
        // If the Node process is busy, still offer local actions promptly.
        let fallback = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update_here(cx, |wb, window, cx| {
                if let Some(request) = &wb.contributions.page {
                    let items = own_entries(&request.context);
                    // An empty menu is worse than one that comes late.
                    if !items.is_empty() {
                        wb.page_menu_reply(id, &items, window, cx);
                    }
                }
            });
        });
        self.contributions.page = Some(Request {
            id,
            panel: panel.into(),
            context,
            position,
            _fallback: fallback,
        });
    }

    pub(in crate::workbench) fn page_menu_reply(
        &mut self,
        id: u64,
        items: &[MenuEntry],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = (self.contributions.page).take_if(|request| request.id == id);
        let Some(request) = request else {
            return;
        };
        let Some(page) = self.page(&request.panel) else {
            return;
        };
        // What somebody chooses goes to the place with the keyboard.
        if window.focused(cx).is_none() {
            window.focus(&page.panel.focus_handle(cx), cx);
        }
        let menu = Contributions::build_menu(items, 1, &|item, command| {
            let action = PageCommand {
                menu: id,
                panel: request.panel.clone(),
                id: command.into(),
            };
            (item.title.clone(), Box::new(action))
        });
        #[cfg(feature = "smoke")]
        if ["MARKDOWN_PREVIEW", "DIAGRAMS"]
            .iter()
            .any(|name| std::env::var_os(format!("CODE_GPUI_{name}_PROBE")).is_some())
        {
            let entries = items.iter().filter_map(|item| {
                let action = PageCommand {
                    menu: id,
                    panel: request.panel.clone(),
                    id: item.id.clone()?,
                };
                Some((item.title.clone(), action))
            });
            self.contributions.shown = Some((request.position, entries.collect()));
            return;
        }
        menu.show(request.position, window, cx);
    }

    pub(in crate::workbench) fn run_page_menu(
        &mut self,
        action: &PageCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page(&action.panel) else {
            return;
        };
        if let Some((_, _, what)) = CLIPBOARD.iter().find(|(id, _, _)| *id == action.id) {
            if let Err(error) = page.panel.clipboard(*what) {
                self.message("error", format!("Could not use the clipboard. {error}"), cx);
            }
        } else {
            self.send(json!({"type":"pageCommand","id":action.menu,"command":action.id}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_can_hide_the_entries_of_the_clipboard() {
        let titles = |context: Value| {
            let entries = own_entries(context.as_object().unwrap());
            entries.into_iter().map(|e| e.title).collect::<Vec<_>>()
        };
        assert_eq!(titles(json!({})), ["Cut", "Copy", "Paste"]);
        let key = "preventDefaultContextMenuItems";
        assert_eq!(titles(json!({ key: false })).len(), 3);
        assert!(titles(json!({ key: true })).is_empty());
        assert!(titles(json!({ key: 1 })).is_empty());
    }
}
