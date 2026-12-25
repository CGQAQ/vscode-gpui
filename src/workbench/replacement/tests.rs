use super::*;
use std::fs;

fn fixture(root: &Path) -> Result<Vec<Match>> {
    fs::create_dir_all(root.join("nested"))?;
    fs::write(root.join("a.txt"), "\u{feff}😀 old_1 old_2\r\nold_3\r\n")?;
    fs::write(root.join("nested/a.txt"), "old_4 old_5")?;
    fs::write(root.join("z.txt"), "old_6")?;
    let query = search::Query {
        term: r"old_(\d)".into(),
        replace: Some(r"item $1\n🎉".into()),
        regex: true,
        ..Default::default()
    };
    Ok(search::find(root, &query, &Buffers::new(), || false)?.hits)
}

#[test]
fn navigation_and_indeterminate_file_checks_preserve_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let hits = fixture(dir.path())?;
    let mut review = Review::new(&hits, false).unwrap();
    assert_eq!(review.counts(), (6, 3));
    review.toggle(0..hits.len());
    review.toggle(4..5);
    review.cursor = 6;
    assert_eq!(review.files, vec![0..3, 3..5, 5..6]);
    assert_eq!((review.cursor, review.current()), (6, 1));
    assert_eq!(review.navigate("left"), Some(0));
    assert_eq!(review.navigate("right"), Some(7));
    assert_eq!(review.navigate("down"), Some(7));
    assert_eq!(review.counts(), (1, 1));
    review.toggle(review.range(review.rows[4]));
    assert_eq!(review.counts(), (2, 1));
    assert_eq!(review.checked, [false, false, false, true, true, false]);
    review.toggle(review.range(review.rows[4]));
    assert_eq!(review.counts(), (0, 0));
    assert!(!review.can_apply());
    review.toggle(0..hits.len());
    assert_eq!(review.counts(), (6, 3));
    assert_eq!(Review::new(&hits, true).unwrap().counts(), (0, 0));
    assert!(Review::new(&[], false).is_none());
    assert_eq!(
        question(1, 1, "a"),
        "Replace 1 occurrence across 1 file with 'a'?"
    );
    assert_eq!(question(6, 3, ""), "Replace 6 occurrences across 3 files?");
    assert!(question(2, 2, &"x".repeat(101)).ends_with("x…'?"));
    Ok(())
}

#[test]
fn selected_multiline_diff_matches_the_batch_even_with_an_unchecked_stale_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let hits = fixture(dir.path())?;
    let mut review = Review::new(&hits, false).unwrap();
    for row in [2, 5, 7] {
        review.toggle(review.range(review.rows[row]));
    }
    assert_eq!(review.checked, [true, false, true, false, true, false]);
    assert_eq!(review.counts(), (3, 2));
    fs::write(&hits[5].path, "external")?;
    let buffers = Buffers::new();
    let selected = review.selected(&hits, 0..hits.len());
    let first = search::preview(&review.selected(&hits, 0..3), &buffers)?;
    let second = search::preview(&review.selected(&hits, 3..5), &buffers)?;
    assert_eq!(first.before.as_ref(), "😀 old_1 old_2\nold_3\n");
    assert_eq!(first.after, "😀 item 1\n🎉 old_2\nitem 3\n🎉\n");
    assert_eq!(second.after, "old_4 item 5\n🎉");
    let batch = search::changes(&selected, &buffers)?;
    assert_eq!(
        (batch[0].text.as_str(), batch[1].text.as_str()),
        (first.after.as_str(), second.after.as_str())
    );
    assert_eq!(
        batch[0].original.as_deref(),
        Some("\u{feff}😀 old_1 old_2\r\nold_3\r\n")
    );
    assert!(search::changes(&hits, &buffers).is_err());
    assert!(search::preview(&selected, &buffers).is_err());
    assert!(search::preview(&[hits[2].clone(), hits[0].clone()], &buffers).is_err());
    assert_eq!(fs::read_to_string(&hits[5].path)?, "external");
    Ok(())
}

#[test]
fn files_that_no_editor_opens_are_left_out_with_a_word() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut hits = fixture(dir.path())?;
    assert_eq!(left_out(&[]), None);
    for name in ["b.log", "c.log", "d.log", "e.log"] {
        fs::write(dir.path().join(name), b"old_7 \xff old_8")?;
    }
    hits.extend(fixture(dir.path())?.into_iter().filter(Match::fixed));
    let review = Review::new(&hits, false).unwrap();
    assert_eq!(review.counts(), (6, 3));
    let said = |hits: &[Match]| left_out(hits).unwrap();
    let hits = &hits[6..];
    assert_eq!(hits.len(), 8);
    let one = "b.log stays as it is, because an editor can't open it.";
    assert_eq!(said(&hits[..2]), one);
    let two = "b.log and c.log stay as they are, because an editor can't open them.";
    assert_eq!(said(&hits[..4]), two);
    let more =
        "b.log, c.log, d.log and 1 more stay as they are, because an editor can't open them.";
    assert_eq!(said(hits), more);
    Ok(())
}

#[test]
fn stale_open_buffer_backing_file_or_changed_bom_disables_review() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let hits = fixture(dir.path())?;
    let path = &hits[0].path;
    let saved = document::read(path)?;
    let sources = Sources {
        buffers: Buffers::from([(path.clone(), (3, saved.text.clone()))]),
        saved: BTreeMap::from([(path.clone(), saved.clone())]),
        query: Default::default(),
        settings: Default::default(),
    };
    sources.verify()?;
    assert!(search::preview(&hits[..3], &sources.buffers).is_ok());
    // The editor still has the same normalized string.
    fs::write(path, saved.text.as_bytes())?;
    assert!(sources.verify().is_err());
    assert!(search::preview(&hits[..3], &sources.buffers).is_err());
    Ok(())
}
