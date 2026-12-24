use gpui_kit::component::input::Rope;

/// Whether two texts are equal. Copies of a text share their parts, so this
/// looks only at what has changed since the copy.
pub fn same_text(a: &Rope, b: &Rope) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let (mut left, mut right) = (a.chunks(), b.chunks());
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) if std::ptr::eq(a, b) || a == b => {}
            (None, None) => return true,
            // Equal texts can have different parts.
            (Some(left), Some(right)) if left.len() == right.len() => return false,
            _ => return a == b,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_texts_are_the_same_in_any_parts() {
        let text = "a line of text é\n".repeat(5000);
        let first = Rope::from(text.as_str());
        let mut second = first.clone();
        assert!(same_text(&first, &second));
        second.insert(40_000, "x");
        assert!(!same_text(&first, &second));
        second.remove(100..101);
        assert_eq!(first.len(), second.len());
        assert!(!same_text(&first, &second));
        second.insert(100, &text[100..101]);
        second.remove(40_000..40_001);
        assert!(same_text(&first, &second));
        // Built from the end, the parts have other sizes.
        let mut third = Rope::new();
        for line in text.split_inclusive('\n').rev() {
            third.insert(0, line);
        }
        assert!(same_text(&first, &third));
        third.remove(0..1);
        third.insert(0, "b");
        assert!(!same_text(&first, &third));
        assert!(same_text(&Rope::new(), &Rope::from("")));
    }
}
