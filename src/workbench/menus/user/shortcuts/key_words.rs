//! Words such as "ctrl shift f" that name the keys of a shortcut.
use super::*;

/// Ctrl, Shift, Alt, the key with a logo, and the key itself.
type Found = [bool; 5];

/// How somebody can write the first four. The others are what menus and
/// `keybindings.json` have.
fn names(os: OperatingSystem) -> [&'static [&'static str]; 4] {
    match os {
        OperatingSystem::Mac => [
            &["⌃", "control", "ctrl"],
            &["⇧", "shift"],
            &["⌥", "option", "alt"],
            &["⌘", "command", "cmd", "meta"],
        ],
        OperatingSystem::Windows => [
            &["ctrl", "control"],
            &["shift"],
            &["alt", "option"],
            &["windows", "win", "meta"],
        ],
        _ => [
            &["ctrl", "control"],
            &["shift"],
            &["alt", "option"],
            &["super", "meta"],
        ],
    }
}

fn held(stroke: &KeybindingKeystroke) -> [bool; 4] {
    let held = stroke.inner().modifiers;
    [held.control, held.shift, held.alt, held.platform]
}

/// What a word says about one stroke.
fn look(
    stroke: Option<&KeybindingKeystroke>,
    word: &str,
    exact: bool,
    os: OperatingSystem,
) -> Found {
    let mut found = Found::default();
    let Some(stroke) = stroke else {
        return found;
    };
    for ((found, held), names) in found.iter_mut().zip(held(stroke)).zip(names(os)) {
        *found = held && names.contains(&word);
    }
    let key = key_names::shown(&stroke.inner().key, OperatingSystem::Windows).to_lowercase();
    let single = |text: &str| text.chars().count() == 1;
    found[4] = match exact || single(&key) || single(word) {
        true => key == word,
        false => key.contains(word),
    };
    found
}

fn join(all: &mut Found, more: Found) -> bool {
    for (all, more) in all.iter_mut().zip(more) {
        *all |= more;
    }
    more.contains(&true)
}

/// Whether the words name keys of a shortcut, first those of its first stroke.
/// They have to be all keys of a stroke if they are `exact`. The search is in
/// lowercase.
pub(super) fn fit(
    strokes: &[KeybindingKeystroke],
    search: &str,
    exact: bool,
    os: OperatingSystem,
) -> bool {
    if strokes.is_empty() {
        return false;
    }
    let same = |label: String| label.to_lowercase() == search;
    if same(key_text(strokes, os)) || same(key_label(strokes, os)) {
        return true;
    }
    let words: Vec<_> = search
        .split([' ', '+'])
        .filter(|word| !word.is_empty())
        .collect();
    let (one, two) = (strokes.first(), strokes.get(1));
    let (mut first, mut second) = (Found::default(), Found::default());
    let mut known = vec![[false; 2]; words.len()];
    let mut in_first = true;
    for (nth, word) in words.iter().enumerate() {
        in_first &= !first[4];
        let mut in_second = !second[4];
        if in_first {
            known[nth][0] = join(&mut first, look(one, word, exact, os));
            if first[4] {
                // What was before the key belongs to it.
                second = Found::default();
                known.iter_mut().for_each(|known| known[1] = false);
                in_second = false;
            }
        }
        if in_second {
            known[nth][1] = join(&mut second, look(two, word, exact, os));
        }
        in_first &= names(os).iter().any(|names| names.contains(word));
    }
    let complete = |stroke: Option<&KeybindingKeystroke>, found: Found| {
        stroke.is_none_or(|stroke| {
            found[4]
                && held(stroke)
                    .iter()
                    .zip(found)
                    .all(|(held, found)| !held || found)
        })
    };
    !words.is_empty()
        && known.iter().all(|known| known.contains(&true))
        && (!exact || complete(one, first) && (!second.contains(&true) || complete(two, second)))
}
