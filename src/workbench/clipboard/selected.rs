//! Linux has a clipboard of its own for what is selected at the moment. The
//! middle mouse button pastes it.
use super::*;
use gpui::{EntityId, Task};
use gpui_kit::component::input::Rope;

pub(in crate::workbench) const PASTE: &str = "editor.action.selectionClipboardPaste";
pub(in crate::workbench) const SETTING: &str = "editor.selectionClipboard";
/// Larger selections stay out, as in VS Code.
const LARGEST: usize = 65536;
const PAUSE: Duration = Duration::from_millis(100);

/// The selection that was seen last, and the task that puts it there.
#[derive(Default)]
pub(in crate::workbench) struct Watch {
    last: Option<(EntityId, Vec<Range<usize>>)>,
    task: Option<Task<()>>,
}

#[cfg(feature = "smoke")]
#[derive(Default)]
struct Fake(Option<String>);

#[cfg(feature = "smoke")]
impl gpui::Global for Fake {}

/// Let a workflow have such a clipboard. Nobody else sees it.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn pretend(text: &str, cx: &mut App) {
    cx.set_global(Fake(Some(text.to_owned())));
}

/// Whether this system has one.
pub(in crate::workbench) fn exists(cx: &App) -> bool {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        return cx.has_global::<Fake>();
    }
    let _ = cx;
    cfg!(any(target_os = "linux", target_os = "freebsd"))
}

pub(in crate::workbench) fn content(cx: &App) -> Option<String> {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        return cx.try_global::<Fake>()?.0.clone();
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    return cx.read_from_primary()?.text();
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        let _ = cx;
        None
    }
}

fn keep(text: String, cx: &mut App) {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        return cx.set_global(Fake(Some(text)));
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    cx.write_to_primary(ClipboardItem::new_string(text));
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let _ = (text, cx);
}

/// The text of all selections, if every cursor has one.
fn selected(text: &Rope, mut ranges: Vec<Range<usize>>) -> Option<String> {
    ranges.sort_unstable_by_key(|range| range.start);
    let mut parts = Vec::new();
    let mut size = 0;
    for range in ranges {
        let part = text.slice(range).to_string();
        size += part.encode_utf16().count();
        if part.is_empty() || size > LARGEST {
            return None;
        }
        parts.push(part);
    }
    Some(parts.join("\n"))
}

/// Put the cursor there and paste.
pub(in crate::workbench) fn paste_at(
    editor: &Entity<EditorState>,
    at: Option<usize>,
    w: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |state, cx| {
        state.focus(w, cx);
        if let Some(at) = at {
            state.set_selected_range(at..at, cx);
        }
    });
    let plain = Rules {
        lines: false,
        spread: false,
        over: false,
        tab_size: 4,
    };
    paste(editor, plain, w, cx);
}

fn paste(editor: &Entity<EditorState>, rules: Rules, w: &mut Window, cx: &mut App) {
    let text = content(cx).filter(|text| !text.is_empty() && is_open(editor, cx));
    let Some(text) = text else { return };
    let new = Text {
        text: text.replace("\r\n", "\n"),
        ..Default::default()
    };
    let state = editor.read(cx);
    let (text, ranges) = (state.value(), state.selections());
    apply(editor, pasted(&text, &ranges, &new, rules), w, cx);
    reveal(editor, cx);
}

impl Workbench {
    /// The cursor of an editor may have moved. The first selection of an
    /// editor that comes to the front was there before.
    pub(in crate::workbench) fn watch_selection(
        &mut self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        if !exists(cx) {
            return;
        }
        let state = editor.read(cx);
        let ranges: Vec<_> = (state.selections().into_iter())
            .map(|(range, _)| range)
            .collect();
        let watch = &mut self.selection_watch;
        let was = watch.last.take();
        let is_new =
            (was.as_ref()).is_some_and(|(id, old)| *id == editor.entity_id() && *old != ranges);
        watch.last = Some((editor.entity_id(), ranges));
        if !is_new {
            return;
        }
        let editor = editor.downgrade();
        watch.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |app, cx| app.keep_selection(&editor, cx));
        }));
    }

    fn keep_selection(&mut self, editor: &gpui::WeakEntity<EditorState>, cx: &mut Context<Self>) {
        let Some(editor) = editor.upgrade() else {
            return;
        };
        let doc = self.text_behind(editor.entity_id());
        let (path, language) = doc.map_or((None, ""), |doc| (doc.path.as_deref(), doc.language()));
        if self.settings.at(path, SETTING, language) == false {
            return;
        }
        let state = editor.read(cx);
        let ranges = state.selections().into_iter().map(|(range, _)| range);
        if let Some(text) = selected(state.text(), ranges.collect()) {
            keep(text, cx);
        }
    }

    pub(in crate::workbench) fn paste_selected(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let own = self.tabs.get(self.active).and_then(Tab::editor);
        if let Some(editor) = own.filter(|_| exists(cx)).cloned() {
            paste(&editor, self.clipboard_rules(&editor), w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cursor_needs_a_selection() {
        let text = Rope::from("one two\nthree");
        let get = |ranges: &[Range<usize>]| selected(&text, ranges.to_vec());
        assert_eq!(get(&[4..7, 0..3]).as_deref(), Some("one\ntwo"));
        assert_eq!(get(&[4..7, 0..0]), None);
        let long = Rope::from("x".repeat(LARGEST + 1));
        let first = |count| selected(&long, std::iter::once(0..count).collect());
        assert!(first(LARGEST).is_some());
        assert_eq!(first(LARGEST + 1), None);
    }
}
