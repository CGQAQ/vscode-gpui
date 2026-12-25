//! What a terminal cannot do without the workbench: its menu, a setting that
//! a question changes, and the bell beside its name.
use super::*;
use crate::{terminal::Wish, workbench::menus::MenuSpot};
use gpui::{Pixels, Point};

impl Workbench {
    pub(super) fn serve_terminal(
        &self,
        id: Id,
        term: &Entity<Terminal>,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        self.hear_terminal(id, term, cx, move |app, wish, w, cx| match wish {
            Wish::Menu(at) => app.show_terminal_menu(id, false, *at, w, cx),
            Wish::NoWarning => {
                let key = "terminal.integrated.enableMultiLinePasteWarning";
                if let Err(error) = app.write_preference(false, key, json!("never"), cx) {
                    app.message("warn", format!("Could not save the choice. {error:#}"), cx);
                }
            }
            Wish::Ring => app.ring(id, cx),
            Wish::Named => {
                if app.name_terminals(cx) {
                    app.title(w);
                }
            }
            Wish::Started if matches!(id, Id::Shell(_)) => app.introduce_shell(id, cx),
            Wish::Started => {}
            Wish::Ended(end) => app.terminal_ended(id, end, w, cx),
            Wish::Suggest(ask) => app.suggest_wish(*ask, w, cx),
            Wish::Command(at, more) => app.sign_menu(id, *more, cx).show(*at, w, cx),
            Wish::Fixable => app.signal(signals::Signal::TerminalQuickFix, cx),
            Wish::Fixes(at) => app.fix_menu(id, cx).show(*at, w, cx),
            Wish::Sticky(at) => app.sticky_menu().show(*at, w, cx),
            Wish::Open(target) => app.open_link_target(id, target.clone(), w, cx),
            Wish::Note(note) => app.terminal_note(id, note, w, cx),
        })
    }

    /// The menu of a terminal or of its tab, with what extensions add.
    pub(super) fn show_terminal_menu(
        &mut self,
        id: Id,
        tab: bool,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (about, menu, place, mut all) = match tab {
            true => (
                "terminal-tab",
                self.terminal_tab_menu(id, cx),
                "terminal/title/context",
                self.terminals_with(id),
            ),
            false => (
                "terminal",
                self.terminal_menu(id, cx),
                "terminal/context",
                vec![id],
            ),
        };
        // The one under the pointer is the first.
        all.sort_by_key(|other| *other != id);
        let all = all.into_iter().filter_map(Id::address);
        let all: Vec<_> = all.map(|(id, own)| json!({"id":id, "own":own})).collect();
        let keys = self.terminal_keys(w, cx);
        let known = keys.all().iter().map(|(name, value)| {
            let value = serde_json::from_str(value).unwrap_or_else(|_| json!(value));
            ((*name).to_owned(), value)
        });
        let known: serde_json::Map<String, Value> = known.collect();
        let spot = MenuSpot::new(place, Some(0), json!({"terminals":all, "known":known}));
        self.ask_and_show(about, menu, spot, at, w, cx);
    }

    fn ring(&mut self, id: Id, cx: &mut Context<Self>) {
        // One setting was for both in earlier versions of Code - OSS.
        let both = *self.terminal_setting("enableBell") == true;
        self.ring_bell(both, cx);
        let get = |key: &str| self.settings.get(&format!("terminal.integrated.{key}"), "");
        let time = get("bellDuration")
            .as_f64()
            .unwrap_or(1000.)
            .clamp(0., 60_000.);
        let time = Duration::from_millis(time as u64);
        if get("enableVisualBell") != true && !both {
            return;
        }
        let Some(pane) = self.terminals.panes.get_mut(&id) else {
            return;
        };
        pane.bell = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |app, cx| {
                if let Some(pane) = app.terminals.panes.get_mut(&id) {
                    pane.bell = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(in crate::workbench) fn terminal_menu(&self, id: Id, cx: &gpui::App) -> NativeMenu {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return NativeMenu::new();
        };
        let run = |id| Box::new(Cmd(id));
        let selected = pane.terminal.read(cx).has_selection();
        let menu = NativeMenu::new()
            .menu_with_disabled(
                "Copy",
                !selected,
                run("workbench.action.terminal.copySelection"),
            )
            .menu_with_disabled(
                "Copy as HTML",
                !selected,
                run("workbench.action.terminal.copySelectionAsHtml"),
            )
            .menu("Paste", run("workbench.action.terminal.paste"))
            .menu("Select All", run("workbench.action.terminal.selectAll"))
            .separator()
            .menu("Clear", run("workbench.action.terminal.clear"))
            .separator()
            .menu("Kill Terminal", run("workbench.action.terminal.kill"))
            .separator()
            .menu_with_check(
                "Toggle Size to Content Width",
                self.fits_content(id, cx),
                run("workbench.action.terminal.sizeToContentWidth"),
            );
        match self.task_of(id).is_some() {
            true => menu.separator().menu("Rerun Task", run(tasks::RERUN)),
            false => menu,
        }
    }
}
