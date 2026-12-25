//! Commands with their keys, for an area without an editor and the start page.
use super::*;

/// How many there are, if they have keys.
const MOST: usize = 4;

type Hint = (&'static str, &'static str);

const ALL: Hint = ("commands", "Show All Commands");
/// Without a folder, the ways to get one come first.
const NO_FOLDER: [Hint; 3] = [
    ("recent", "Open Recent"),
    ("open", "Open File"),
    ("folder", "Open Folder"),
];
const OTHERS: [Hint; 5] = [
    ("quick", "Go to File"),
    (find_view::FIND, "Find in Files"),
    ("terminal", "Toggle Terminal"),
    ("debug.start", "Start Debugging"),
    ("settings", "Open Settings"),
];

fn hints(folder: bool) -> impl Iterator<Item = Hint> {
    let ways = NO_FOLDER.into_iter().filter(move |_| !folder);
    [ALL].into_iter().chain(ways).chain(OTHERS)
}

/// The keys of a label such as `Ctrl+K Ctrl+O` or `⇧⌘P`, one by one.
fn caps(label: &str) -> Vec<Vec<&str>> {
    let one = |stroke| {
        let (mut rest, mut caps): (&str, _) = (stroke, vec![]);
        loop {
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let (end, next) = match rest.find('+') {
                _ if rest.len() > first && rest.starts_with(['⌃', '⌥', '⇧', '⌘']) => {
                    (first, first)
                }
                Some(at) if at > 0 && at + 1 < rest.len() => (at, at + 1),
                _ => break,
            };
            caps.push(&rest[..end]);
            rest = &rest[next..];
        }
        caps.push(rest);
        caps
    };
    label.split_whitespace().map(one).collect()
}

impl Workbench {
    pub(super) fn key_hints(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let folder = self.has_folder();
        let known: Vec<_> = hints(folder)
            .filter_map(|(id, text)| {
                let default = COMMANDS.iter().find(|command| command.0 == id)?.2;
                let keys = self.palette_shortcut(id, default, cx);
                (!keys.is_empty()).then_some((id, text, keys))
            })
            .take(MOST)
            .collect();
        let mut hints = col()
            .gap(px(13.))
            .flex_1()
            .child(roles::title("Keyboard Shortcuts").text_size(px(18.)));
        for (id, text, keys) in known {
            let strokes = caps(&keys).into_iter().map(|caps| {
                let caps = caps.into_iter().map(|key| {
                    row()
                        .h(px(21.))
                        .min_w(px(21.))
                        .px(px(3.))
                        .justify_center()
                        .rounded(px(3.))
                        .key_cap(cx)
                        .child(key.to_owned())
                });
                row().gap(px(3.)).children(caps)
            });
            let strokes = row().flex_shrink_0().gap(px(8.)).children(strokes);
            let line = row()
                .id(SharedString::from(format!("welcome-{id}")))
                .named(Role::Button, roles::words([say(text), &keys]))
                .gap(px(16.))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(colors.bright)))
                .child(div().truncate().child(say(text)))
                .child(spacer())
                .child(strokes)
                .on_click(cx.listener(move |app, _, w, cx| app.command(&Cmd(id), w, cx)));
            hints = hints.child(self.reachable(format!("start-key-{id}"), line, cx));
        }
        hints
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_has_its_keys_one_by_one() {
        assert_eq!(caps("Ctrl+Shift+P"), [["Ctrl", "Shift", "P"]]);
        assert_eq!(caps("Ctrl+K Ctrl+O"), [["Ctrl", "K"], ["Ctrl", "O"]]);
        assert_eq!(caps("Ctrl++"), [["Ctrl", "+"]]);
        assert_eq!(caps("⇧⌘P"), [["⇧", "⌘", "P"]]);
        assert_eq!(caps("⌃⌘"), [["⌃", "⌘"]]);
        assert_eq!(caps("F5"), [["F5"]]);
    }

    #[test]
    fn every_hint_is_a_command() {
        for (id, _) in hints(false) {
            assert!(COMMANDS.iter().any(|command| command.0 == id), "{id}");
        }
        assert_eq!(hints(true).nth(1), Some(OTHERS[0]));
        assert_eq!(hints(false).nth(1), Some(NO_FOLDER[0]));
    }
}
