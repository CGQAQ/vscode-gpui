//! A native context menu can outlive the selected thread, source or pause.
//! Capture its exact target and revalidate before sending a DAP operation.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct DebugCursor {
    jump: bool,
    session: Option<String>,
    context: Option<String>,
    path: Option<PathBuf>,
    uri: Option<String>,
    position: Pos,
    /// A line that was clicked, wherever the cursor is.
    is_line: bool,
}

impl Workbench {
    /// Run a paused program to a line of the active file.
    pub(super) fn line_target(&self, line: usize, cx: &App) -> Option<DebugCursor> {
        let target = self.cursor_target(false, cx)?;
        (self.debug.status == Status::Paused).then(|| DebugCursor {
            position: Pos {
                line: line.saturating_sub(1),
                character: 0,
            },
            is_line: true,
            ..target
        })
    }

    fn cursor_target(&self, jump: bool, cx: &App) -> Option<DebugCursor> {
        match self.debug.status {
            Status::Paused
                if self.debug.context.is_some() && (!jump || self.debug.supports_jump) => {}
            Status::Idle if !jump => {}
            _ => return None,
        }
        let tab = self.tabs.get(self.active)?;
        let (path, uri, position) = match tab {
            Tab::Virtual(source)
                if source.debug_session.is_some()
                    && source.debug_session == self.debug.session_id =>
            {
                (None, Some(source.uri.clone()), source.current(cx).1)
            }
            _ => {
                let doc = tab.doc()?;
                (Some(doc.path.clone()?), None, doc.current_selection(cx).1)
            }
        };
        Some(DebugCursor {
            jump,
            session: self.debug.session_id.clone(),
            context: self.debug.context.clone(),
            path,
            uri,
            position,
            is_line: false,
        })
    }

    pub(in crate::workbench) fn cursor_debug_menu(
        &self,
        mut menu: NativeMenu,
        cx: &App,
    ) -> NativeMenu {
        if self.debug.status != Status::Idle {
            menu = selection::menu(menu);
        }
        if self.debug.status == Status::Paused
            && let Some(target) = self.cursor_target(false, cx)
        {
            menu = menu.menu("Run to Cursor", Box::new(target));
            if let Some(target) = self.cursor_target(true, cx) {
                menu = menu.menu("Jump to Cursor", Box::new(target));
            }
            if self.debug.supports_targets {
                menu = menu.menu("Step Into Target", Box::new(Cmd("debug.stepIntoTarget")));
            }
        }
        if self.debug.can_disassemble() {
            menu = menu.menu("Open Disassembly View", Box::new(Cmd(disassembly::OPEN)));
        }
        if self.debug.status != Status::Idle {
            menu = menu.separator();
        }
        menu
    }

    pub(super) fn debug_cursor(&mut self, jump: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.cursor_target(jump, cx) {
            self.run_debug_cursor(&target, window, cx);
        } else {
            let text = if jump {
                "Select a paused frame and source in a debugger that supports Jump to Cursor."
            } else {
                "Open a saved source file to start debugging or pause at a stack frame."
            };
            self.message("info", text, cx);
        }
    }

    pub(in crate::workbench) fn run_debug_cursor(
        &mut self,
        target: &DebugCursor,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut current = self.cursor_target(target.jump, cx);
        if target.is_line
            && let Some(current) = &mut current
        {
            current.position = target.position;
            current.is_line = true;
        }
        if current.as_ref() != Some(target) || !self.require_trust(cx) {
            return;
        }
        let action = if target.jump {
            "jumpToCursor"
        } else {
            "runToCursor"
        };
        self.send(
            json!({"type":"debug","action":action,"sessionId":target.session,
            "context":target.context,"path":target.path,"uri":target.uri,
            "line":target.position.line+1,"column":target.position.character+1}),
        );
    }
}
