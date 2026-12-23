//! The commands of the view, their keys, and what conditions of key bindings
//! can ask about it.
use super::*;

pub(super) const FOCUS: &str = "togglePeekWidgetFocus";
pub(super) const NEXT: &str = "goToNextReference";
pub(super) const PREVIOUS: &str = "goToPreviousReference";
pub(super) const CLOSE: &str = "closeReferenceSearch";
pub(super) const REVEAL: &str = "revealReference";
pub(super) const SIDE: &str = "openReferenceToSide";
pub(super) const OPEN: &str = "openReference";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, FOCUS | NEXT | PREVIOUS | CLOSE | REVEAL | SIDE | OPEN)
}

/// Commands that mean nothing without a view or a list of symbols.
pub(in crate::workbench) fn view_only(id: &str) -> bool {
    handles(id) || matches!(id, goto::NEXT | goto::CANCEL)
}

/// Keys that work only while there is a view or a next symbol.
pub(in crate::workbench) fn keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    [
        (CLOSE, "escape"),
        (CLOSE, "shift-escape"),
        (NEXT, "f4"),
        (NEXT, "f12"),
        (PREVIOUS, "shift-f4"),
        (PREVIOUS, "shift-f12"),
        (REVEAL, "enter"),
        (SIDE, "ctrl-enter"),
        (goto::NEXT, "f12"),
        (goto::CANCEL, "escape"),
    ]
    .into_iter()
    .chain(mac.then_some((REVEAL, "cmd-down")))
}

#[derive(Clone, Copy, Debug, Default)]
struct Context {
    /// The part of an open view with the focus.
    part: Option<Part>,
    /// The list has selected a place instead of a file.
    place: bool,
    /// Escape leaves the view open.
    stable: bool,
    /// F12 goes to another symbol, and the text has the focus.
    symbols: bool,
}

impl Context {
    fn allows(&self, id: &str, key: &str) -> bool {
        let inside = matches!(self.part, Some(Part::List | Part::Preview));
        match id {
            // In the text around the view these keys still ask anew.
            NEXT | PREVIOUS if key.ends_with("f12") => inside,
            NEXT | PREVIOUS => self.part.is_some(),
            CLOSE => self.part.is_some() && !self.stable,
            REVEAL | SIDE => self.part == Some(Part::List) && self.place,
            goto::NEXT | goto::CANCEL => self.symbols,
            _ => false,
        }
    }

    fn command(&self, key: &Keystroke, os: OperatingSystem) -> Option<&'static str> {
        let pressed = |keys: &str| {
            Keystroke::parse_with_os(keys, os)
                .is_ok_and(|other| other.key == key.key && other.modifiers == key.modifiers)
        };
        keys(os)
            .find(|(id, keys)| self.allows(id, keys) && pressed(keys))
            .map(|(id, _)| id)
    }
}

impl Workbench {
    pub(in crate::workbench) fn peek_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> {
        let part = self.peek_part(w, cx);
        [
            ("referenceSearchVisible", self.peek.is_some()),
            ("inReferenceSearchEditor", part == Some(Part::Preview)),
            ("hasSymbols", self.has_symbols()),
        ]
        .into_iter()
        // Nothing is known about other lists.
        .chain((part == Some(Part::List)).then_some(("listFocus", true)))
    }

    pub(in crate::workbench) fn peek_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if self.peek.is_none() && !self.has_symbols() {
            return false;
        }
        let editor = self.tabs.get(self.active).and_then(Tab::text_editor);
        if editor.is_some_and(|editor| editor.read(cx).is_composing()) {
            return false;
        }
        let in_text = editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(w));
        let context = Context {
            part: self.peek_part(w, cx),
            place: matches!(&self.peek, Some(peek) if matches!(peek.selected, Row::Place(_))),
            stable: self.settings.get("editor.stablePeek", "") == true,
            symbols: in_text && self.has_symbols(),
        };
        // The next key of a chord belongs to that chord.
        if self.picker.is_some() || w.has_pending_keystrokes() {
            return false;
        }
        if let Some(id) = context.command(key, cx.platform_info().os) {
            if self.takes_key(id, key, w, cx) {
                return false;
            }
            if view_only(id) && !handles(id) {
                self.go_command(id, w, cx);
            } else {
                self.peek_command(id, w, cx);
            }
            return true;
        }
        context.part == Some(Part::List) && self.peek_list_key(key, w, cx)
    }

    /// Commands for the text around the view must not change it from inside
    /// the view. The preview has its own keys to move and select.
    pub(in crate::workbench) fn peek_refuses(&self, id: &str, w: &Window, cx: &App) -> bool {
        matches!(self.peek_part(w, cx), Some(Part::List | Part::Preview))
            && (line_commands::is_command(id)
                || editor_commands::handles(id)
                || multi_cursor::is_command(id)
                || indentation::handles(id)
                || folding::is_command(id)
                || goto::handles(id)
                || matches!(
                    id,
                    "hover"
                        | "renameSymbol"
                        | "codeAction"
                        | "complete"
                        | "signature"
                        | "inline.trigger"
                        | "format"
                        | "formatSelection"
                        | "formatChanges"
                        | "expandSelection"
                        | "shrinkSelection"
                ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OS: OperatingSystem = OperatingSystem::Windows;

    fn command(context: Context, keys: &str) -> Option<&'static str> {
        context.command(&Keystroke::parse_with_os(keys, OS).unwrap(), OS)
    }

    fn inside(part: Part) -> Context {
        Context {
            part: Some(part),
            place: true,
            ..Default::default()
        }
    }

    #[test]
    fn keys_depend_on_where_the_focus_is() {
        for (part, keys, id) in [
            (Part::List, "enter", Some(REVEAL)),
            (Part::List, "ctrl-enter", Some(SIDE)),
            (Part::List, "f12", Some(NEXT)),
            (Part::List, "shift-escape", Some(CLOSE)),
            (Part::Preview, "shift-f12", Some(PREVIOUS)),
            (Part::Preview, "enter", None),
            (Part::Host, "f4", Some(NEXT)),
            (Part::Host, "shift-f4", Some(PREVIOUS)),
            (Part::Host, "f12", None),
            (Part::Host, "enter", None),
            (Part::Host, "escape", Some(CLOSE)),
        ] {
            assert_eq!(command(inside(part), keys), id, "{part:?} {keys}");
        }
        for (_, keys) in keys(OS) {
            assert_eq!(command(Context::default(), keys), None, "{keys}");
        }
    }

    #[test]
    fn a_stable_view_and_files_have_fewer_keys() {
        let stable = Context {
            stable: true,
            ..inside(Part::Preview)
        };
        assert_eq!(command(stable, "escape"), None);
        assert_eq!(command(stable, "f4"), Some(NEXT));
        let file = Context {
            place: false,
            ..inside(Part::List)
        };
        assert_eq!(command(file, "enter"), None);
    }

    #[test]
    fn symbols_use_the_keys_of_the_text() {
        let symbols = Context {
            symbols: true,
            ..Default::default()
        };
        assert_eq!(command(symbols, "f12"), Some(goto::NEXT));
        assert_eq!(command(symbols, "escape"), Some(goto::CANCEL));
        assert_eq!(command(symbols, "f4"), None);
    }

    #[test]
    fn every_key_leads_to_a_known_command() {
        for os in [OperatingSystem::Mac, OS, OperatingSystem::Linux] {
            for (id, keys) in keys(os) {
                assert!(view_only(id), "{id}");
                assert!(COMMANDS.iter().any(|command| command.0 == id), "{id}");
                assert!(Keystroke::parse_with_os(keys, os).is_ok(), "{keys}");
            }
        }
    }
}
