use super::*;

const CITIES: [&str; 3] = [
    "Zürich\nBern\nBasel\nChur\nGenf\nThun",
    "Zürich\nBern\nChur\nDavos\nGenf\nThun\nfunction f(b:boolean) {}",
    "Zürich\nBern\nBasel (FCB)\nChur\nGenf\nThun\nfunction f(a:number) {}",
];

fn model([base, left, right]: [&str; 3]) -> Model {
    Model::new(base.into(), [left.into(), right.into()])
}

fn opened(texts: [&str; 3], result: &str) -> Model {
    let mut model = model(texts);
    model.open(result.into());
    model
}

fn toggle(model: &mut Model, ix: usize, side: usize) {
    let state = model.states[ix].toggle(side);
    model.set(&[(ix, state)]);
}

fn ranges(model: &Model) -> Vec<[Range<usize>; 4]> {
    let row = |(ix, block): (usize, &Block)| {
        let [a, b] = block.sides.clone();
        [block.base.clone(), a, b, model.result_range(ix)]
    };
    model.blocks.iter().enumerate().map(row).collect()
}

const ONE: [State; 2] = [State::One(0), State::One(1)];

fn both(first: usize, smart: bool) -> State {
    State::Both { first, smart }
}

#[test]
fn both_sides_can_add_the_same_line() {
    let mut model = opened(["line1\nline2", "0\nline1\nline2", "0\nline1\nline2"], "");
    assert_eq!(ranges(&model), [[0..0, 0..1, 0..1, 0..1]]);
    assert_eq!(model.states, [State::Other]);
    toggle(&mut model, 0, 0);
    assert_eq!(model.result.raw(), "0\nline1\nline2");
    toggle(&mut model, 0, 1);
    assert_eq!(model.result.raw(), "0\n0\nline1\nline2");
}

#[test]
fn without_a_base_each_side_is_one_whole_change() {
    let mut model = opened(["", "input1", "input2"], "");
    assert_eq!(ranges(&model), [[0..1, 0..1, 0..1, 0..1]]);
    assert_eq!((model.states[0], model.open_count()), (State::Base, 1));
    toggle(&mut model, 0, 0);
    assert_eq!(model.result.raw(), "input1");
    model.set(&[(0, State::One(1))]);
    assert_eq!(model.result.raw(), "input2");
    // One after the other, by lines.
    model.set(&[(0, both(0, false))]);
    assert_eq!(model.result.raw(), "input1\ninput2");
}

#[test]
fn changes_of_different_letters_are_combined() {
    let mut model = opened(["hello", "hallo", "helloworld"], "");
    assert_eq!(model.states, [State::Other]);
    toggle(&mut model, 0, 0);
    toggle(&mut model, 0, 1);
    assert_eq!(model.result.raw(), "halloworld");
    assert_eq!(model.states, [both(0, true)]);
    // The same letters changed twice have no combination.
    let mut model = self::model(["a", "b", "c"]);
    assert!(!model.blocks[0].can_combine());
    model.set(&[(0, both(0, true))]);
    assert_eq!((model.states[0], model.result.raw()), (ONE[1], "c"));
}

#[test]
fn lines_added_at_the_end_are_combined() {
    let mut model = opened(CITIES, "Zürich\nBern\nBasel\nChur\nDavos\nGenf\nThun");
    let conflicts: Vec<_> = model.blocks.iter().map(Block::conflicting).collect();
    assert_eq!(conflicts, [true, false, true]);
    assert_eq!(
        ranges(&model),
        [
            [2..3, 2..2, 2..3, 2..3],
            [4..4, 3..4, 4..4, 4..5],
            [6..6, 6..7, 6..7, 7..7],
        ]
    );
    assert_eq!(model.states, [State::Base, ONE[0], State::Base]);
    assert_eq!(model.open_count(), 2);
    toggle(&mut model, 2, 0);
    toggle(&mut model, 2, 1);
    assert!(model.blocks[2].ordered());
    assert_eq!(
        model.result.raw(),
        "Zürich\nBern\nBasel\nChur\nDavos\nGenf\nThun\nfunction f(b:boolean) {}\nfunction f(a:number) {}"
    );
}

#[test]
fn the_result_starts_with_everything_that_has_no_conflict() {
    let mut model = model(CITIES);
    let start = "Zürich\nBern\nBasel\nChur\nDavos\nGenf\nThun";
    assert_eq!(model.result.raw(), start);
    assert_eq!(model.states, [State::Base, ONE[0], State::Base]);
    assert_eq!((model.open_count(), model.done(1)), (2, true));
    for (side, last) in [(0, "f(b:boolean)"), (1, "f(a:number)")] {
        let changes: Vec<_> = (0..3)
            .map(|ix| (ix, State::Base.with(side, true, false)))
            .collect();
        model.set(&changes);
        assert!(model.result.raw().contains(last));
        assert_eq!(model.open_count(), 0);
    }
    // A side without a change here gives the lines of the base.
    assert_eq!(model.result.raw(), CITIES[2]);
    model.reset();
    assert_eq!((model.result.raw(), model.open_count()), (start, 2));
    // The same change on both sides needs no decision either.
    let same = self::model(["a\nb\n", "x\nb\n", "x\nb\n"]);
    assert_eq!((same.result.raw(), same.open_count()), ("x\nb\n", 0));
}

#[test]
fn combinations_leave_out_what_has_the_left_side() {
    let mut model = model(["a\nb\nc\nd\n", "x\nb\nc1\nd\n", "y\nb\nc\nnew\nd\n"]);
    let count = model.blocks.len();
    let combined = model.combinations();
    assert!(combined.len() < count && combined.iter().all(|(_, state)| *state == both(0, true)));
    model.set(&combined);
    assert!(
        model.result.raw().contains("c1\nnew\n"),
        "{}",
        model.result.raw()
    );
    assert!(model.combinations().is_empty());
}

#[test]
fn typing_in_one_place_is_a_decision_until_it_is_undone() {
    let mut model = model(["a\nb\nc\nd\n", "1\nb\nc\n1\n", "2\nb\nc\n2\n"]);
    assert_eq!((model.blocks.len(), model.open_count()), (2, 2));
    model.edited("a\nb!\nc\nd\n".into(), false);
    // The first place ends where the changed line starts.
    assert_eq!((model.done(0), model.done(1)), (true, false));
    model.edited("a\nb!\nc\nmine\nnew\n".into(), false);
    assert_eq!(model.states, [State::Other; 2]);
    assert_eq!(model.result_range(1), 3..5);
    assert_eq!(model.open_count(), 0);
    model.edited("a\nb!\nc\nd\n".into(), true);
    assert_eq!((model.done(1), model.states[1]), (false, State::Base));
    model.edited("a\nb\nc\nd\n".into(), true);
    assert_eq!(model.open_count(), 2);
    // Typing the lines of one side is the same as accepting them.
    model.edited("2\nb\nc\nd\n".into(), false);
    assert_eq!(model.states, [ONE[1], State::Base]);
    model.compared(compare(&model.base, &model.result, true));
    assert_eq!(model.states, [ONE[1], State::Base]);
}

#[test]
fn accepting_replaces_lines_typed_next_to_a_place() {
    let mut model = model(["a\nb\nc\nd\n", "a\nB\nc\nd\n", "a\nX\nc\nd\n"]);
    model.edited("a\nb\nmore\nc\nD\n".into(), false);
    model.compared(compare(&model.base, &model.result, true));
    assert_eq!(model.states, [State::Other]);
    model.set(&[(0, ONE[1])]);
    assert_eq!(model.result.raw(), "a\nX\nc\nD\n");
    model.set(&[(0, State::Base)]);
    assert_eq!((model.result.raw(), model.done(0)), ("a\nb\nc\nD\n", true));
}

#[test]
fn a_quick_look_at_an_edit_covers_a_complete_comparison() {
    let lines = ["x", "y", "a", "b"];
    let text = |mut n: usize| {
        let mut out = Vec::new();
        while n > 0 {
            out.push(lines[n % 4]);
            n /= 4;
        }
        Text::new(out.join("\n"))
    };
    for n in (0..4096).step_by(7) {
        let (base, old, new) = (text(1234), text(n), text(n * 31 % 4096));
        let (from, to) = changed_lines(&old, &new);
        let mut at = (0, 0);
        for hunk in shifted(&compare(&base, &old, true), from, to) {
            let (a, b) = (at.0..hunk.old.start, at.1..hunk.new.start);
            assert_eq!(a.len(), b.len());
            assert!(base.lines(a).eq(new.lines(b)));
            at = (hunk.old.end, hunk.new.end);
        }
        assert!(base.lines(at.0..base.len()).eq(new.lines(at.1..new.len())));
    }
}

#[test]
fn states_change_like_the_boxes_beside_the_lines() {
    let base = State::Base;
    assert_eq!(base.toggle(1), ONE[1]);
    assert_eq!(ONE[1].toggle(0), both(1, true));
    assert_eq!(ONE[1].with(0, true, false), both(1, false));
    assert_eq!(ONE[1].toggle(1), base);
    assert_eq!(both(1, true).toggle(1), ONE[0]);
    assert_eq!(State::Other.toggle(0), ONE[0]);
    assert_eq!(State::Other.with(0, false, true), State::Other);
}

#[test]
fn the_start_never_loses_a_line_or_a_choice() {
    let start = |texts: [&str; 3]| {
        let model = model(texts);
        (model.result.raw().to_owned(), model.open_count())
    };
    let same = |text: &str| (text.to_owned(), 0);
    assert_eq!(start(["a\nb\nc", "A\nb\nc", "a\nb\nC"]), same("A\nb\nC"));
    assert_eq!(
        start(["a\nb\nc\n", "b\nc\n", "a\nb\nc\nextra\n"]),
        same("b\nc\nextra\n")
    );
    assert_eq!(start(["", "new", "new"]), same("new"));
    assert_eq!(start(["all\n", "", ""]), same(""));
    assert_eq!(start(["a\n", "a\nλ\n", "a\nλ\n"]), same("a\nλ\n"));
    for texts in [
        ["", "a\n", "b\n"],
        ["a\nb\nc\nd\ne\n", "A\nb\nC\nd\ne\n", "replacement\nd\ne\n"],
        ["a\nb\n", "a\n", "a\nchanged\n"],
        ["a\n", "a\nx\n", "a\ny\n"],
        ["a\n", "one", "a\ntwo\n"],
        // Lines that touch are one conflict, as for Git.
        ["a\n", "a\nb\n", "A\n"],
    ] {
        let mut model = model(texts);
        assert_eq!(model.open_count(), 1, "{texts:?}");
        for side in SIDES {
            model.set(&[(0, State::One(side))]);
            assert_eq!(model.result.raw(), texts[side + 1]);
        }
    }
}

#[test]
fn the_older_algorithm_gives_the_same_texts() {
    for texts in [
        CITIES,
        ["", "a\n", "b\n"],
        ["a\nb\n", "a\n", "a\nchanged\n"],
        ["a\n", "a\nx\n", "a\ny\n"],
        ["a\nb", "a", "a\nb\nc"],
        ["one two three\n", "1 two three\n", "one two 3\n"],
    ] {
        let [base, left, right] = texts.map(str::to_owned);
        let mut model = Model::with(base, [left, right], false);
        let all: Vec<_> = (0..model.blocks.len()).collect();
        for side in SIDES {
            let take = |ix: &usize| (*ix, State::One(side));
            model.set(&all.iter().map(take).collect::<Vec<_>>());
            if all.iter().all(|&ix| model.blocks[ix].changed(side)) {
                assert_eq!(model.result.raw(), texts[side + 1]);
            }
        }
        for &ix in &all {
            if model.blocks[ix].can_combine() {
                model.set(&[(ix, both(0, true))]);
                assert_eq!(model.read(ix), both(0, true), "{texts:?}");
            }
        }
    }
    let line = |a: &str, b: &str| format!("{a} two {b}\n");
    let sides = [line("1", "three"), line("one", "3")];
    let mut model = Model::with(line("one", "three"), sides, false);
    model.set(&[(0, both(0, true))]);
    assert_eq!(model.result.raw(), "1 two 3\n");
}

#[test]
fn another_algorithm_keeps_what_is_done_and_the_steps_before() {
    let text = |letters: [&str; 2], last: &str| {
        let lines = |letters: &str| {
            letters
                .chars()
                .flat_map(|ch| [ch, '\n'])
                .collect::<String>()
        };
        let [first, second] = letters.map(lines);
        format!("{first}}}\n{second}the same line\n{last}\n")
    };
    let base = text(["abcdef", "ghijkl"], "end");
    let left = text(["ABCDEF", "GHIJKL"], "left");
    let right = text(["123456", "789!?+"], "right");
    let mut model = Model::new(base, [left, right]);
    assert_eq!((model.blocks.len(), model.open_count()), (2, 2));
    let start = model.result.raw().to_owned();
    toggle(&mut model, 0, 0);
    let text = model.result.raw().to_owned();

    let mut old = model.compared_with(false);
    assert_eq!((old.advanced, old.result.raw()), (false, text.as_str()));
    assert_eq!((old.blocks.len(), old.open_count()), (3, 1));
    assert_eq!(old.states, [ONE[0], ONE[0], State::Base]);
    // Undoing the step before the change of the setting.
    old.edited(start, true);
    assert_eq!((old.states[0], old.open_count()), (State::Base, 3));

    let mut old = model.compared_with(false);
    old.set(&[(0, State::One(1))]);
    let next = old.compared_with(true);
    assert_eq!((next.blocks.len(), next.open_count()), (2, 1));
    assert_eq!(next.states[0], State::Other);
}
