//! The words in empty fields. A field keeps them, so they must be written
//! again when the language of the app changes.
use super::parts::translated;
use gpui::{App, Context, EntityId, Window};
use gpui_kit::base::input::{InputBaseState, InputModeKind};
use std::cell::RefCell;

/// Writes a text into a field. A field that is gone says no.
type Write = Box<dyn Fn(&'static str, &mut App) -> bool>;

struct Field {
    id: EntityId,
    text: &'static str,
    write: Write,
}

thread_local! {
    static FIELDS: RefCell<Vec<Field>> = const { RefCell::new(vec![]) };
}

pub(crate) trait Hint: Sized {
    /// What a new field shows while it is empty, in the language of the app.
    fn hint(self, text: &'static str, w: &Window, cx: &mut Context<Self>) -> Self;
    /// Another text for the same field.
    fn change_hint(&mut self, text: &'static str, w: &mut Window, cx: &mut Context<Self>);
}

impl<M: InputModeKind + 'static> Hint for InputBaseState<M> {
    fn hint(self, text: &'static str, w: &Window, cx: &mut Context<Self>) -> Self {
        note(text, w, cx);
        let id = cx.entity_id();
        cx.on_release(move |_, _| {
            FIELDS.with_borrow_mut(|fields| fields.retain(|field| field.id != id));
        })
        .detach();
        self.placeholder(translated(text))
    }

    fn change_hint(&mut self, text: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        note(text, w, cx);
        self.set_placeholder(translated(text), w, cx);
    }
}

fn note<M: InputModeKind + 'static>(
    text: &'static str,
    w: &Window,
    cx: &mut Context<InputBaseState<M>>,
) {
    let id = cx.entity_id();
    let (field, window) = (cx.weak_entity(), w.window_handle());
    let write = move |text, cx: &mut App| {
        let done = window.update(cx, |_, w, cx| {
            field.update(cx, |field, cx| {
                field.set_placeholder(translated(text), w, cx);
            })
        });
        matches!(done, Ok(Ok(())))
    };
    FIELDS.with_borrow_mut(|fields| {
        fields.retain(|field| field.id != id);
        fields.push(Field {
            id,
            text,
            write: Box::new(write),
        });
    });
}

/// After the language of the app has changed.
pub(super) fn refresh(cx: &mut App) {
    // A window that is being drawn can't be changed now.
    cx.defer(|cx| {
        let mut fields = FIELDS.take();
        fields.retain(|field| (field.write)(field.text, cx));
        // Others can have come meanwhile.
        FIELDS.with_borrow_mut(|new| new.extend(fields));
    });
}
