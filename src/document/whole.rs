use gpui::SharedString;
use gpui_kit::component::input::Rope;
use std::sync::Arc;

/// The text of an editor in one piece. The editor's own `value` copies it
/// several times, which a user feels at each letter in a very long text.
pub fn whole(text: &Rope) -> SharedString {
    let mut bytes = Arc::<[u8]>::new_uninit_slice(text.len());
    let mut rest = Arc::get_mut(&mut bytes).unwrap();
    for chunk in text.chunks() {
        let (part, next) = rest.split_at_mut(chunk.len());
        part.write_copy_of_slice(chunk.as_bytes());
        rest = next;
    }
    assert!(rest.is_empty());
    // SAFETY: The parts of the text have filled all bytes, and each of them
    // is valid UTF-8. `str` has the layout of `[u8]`.
    let text: Arc<str> = unsafe { Arc::from_raw(Arc::into_raw(bytes.assume_init()) as *const str) };
    text.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_text_has_all_parts_in_their_order() {
        for text in ["", "é", &"Zeile é 🌿\n".repeat(3000)] {
            let mut rope = Rope::from(text);
            assert_eq!(whole(&rope), text);
            rope.insert(0, "a🌿");
            assert_eq!(whole(&rope), format!("a🌿{text}"));
        }
    }
}
