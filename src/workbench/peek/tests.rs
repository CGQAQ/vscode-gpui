use super::*;

/// Files with some places each.
fn step(files: &[usize], open: &[usize], selected: Row, key: &str) -> Option<Step> {
    let list = files.iter().enumerate().flat_map(|(file, count)| {
        (0..*count).map(move |line| Target {
            path: format!("/{file}").into(),
            start: Pos { line, character: 0 },
            end: Pos { line, character: 1 },
        })
    });
    let places = Places {
        list: list.collect(),
        best: 0,
        texts: Default::default(),
    };
    let open = open.iter().copied().collect();
    super::step(&rows(&places, &open), &places, &open, selected, key, 2)
}

#[test]
fn one_file_has_no_row_of_its_own() {
    let to = |ix| Some(Step::Select(Row::Place(ix)));
    assert_eq!(step(&[4], &[0], Row::Place(0), "down"), to(1));
    assert_eq!(step(&[4], &[0], Row::Place(3), "down"), to(3));
    assert_eq!(step(&[4], &[0], Row::Place(0), "up"), to(0));
    assert_eq!(step(&[4], &[0], Row::Place(1), "pagedown"), to(3));
    assert_eq!(step(&[4], &[0], Row::Place(1), "left"), None);
    assert_eq!(step(&[4], &[0], Row::Place(1), "a"), None);
}

#[test]
fn files_open_and_close() {
    let to = |row| Some(Step::Select(row));
    let toggle = |file| Some(Step::Toggle(file));
    let files = [2, 3];
    assert_eq!(step(&files, &[0], Row::Place(1), "down"), to(Row::File(1)));
    assert_eq!(step(&files, &[0], Row::File(1), "down"), to(Row::File(1)));
    assert_eq!(step(&files, &[0], Row::File(1), "right"), toggle(1));
    assert_eq!(step(&files, &[0], Row::File(1), "enter"), toggle(1));
    assert_eq!(step(&files, &[0], Row::File(1), "left"), None);
    assert_eq!(step(&files, &[0, 1], Row::File(1), "left"), toggle(1));
    assert_eq!(
        step(&files, &[0, 1], Row::File(1), "right"),
        to(Row::Place(2))
    );
    assert_eq!(
        step(&files, &[0, 1], Row::Place(4), "left"),
        to(Row::File(1))
    );
    assert_eq!(
        step(&files, &[0, 1], Row::Place(4), "home"),
        to(Row::File(0))
    );
    assert_eq!(step(&files, &[1], Row::File(0), "end"), to(Row::Place(4)));
    // The selected place is in a file that has been closed.
    assert_eq!(step(&files, &[1], Row::Place(0), "down"), to(Row::File(0)));
}
