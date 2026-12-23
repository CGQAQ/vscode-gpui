//! What can be done at one place, with the words of VS Code.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Act {
    Set(State),
    /// Nothing from a side is needed here.
    Ignore(usize),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Action {
    pub text: String,
    pub hint: String,
    /// Nothing for text that only says how things are.
    pub act: Option<Act>,
}

fn action(text: String, hint: String, act: Act) -> Action {
    Action {
        text,
        hint,
        act: Some(act),
    }
}

fn note(text: &str, hint: &str) -> Action {
    Action {
        text: text.into(),
        hint: hint.into(),
        act: None,
    }
}

/// Whether a side has something to offer for a place.
pub(super) fn has(model: &Model, ix: usize, side: usize) -> bool {
    let state = model.states[ix];
    model.blocks[ix].changed(side) && state != State::Other && !state.has(side)
}

pub(super) fn of_side(model: &Model, ix: usize, side: usize, titles: &[String; 2]) -> Vec<Action> {
    if !has(model, ix, side) {
        return Vec::new();
    }
    let (block, state) = (&model.blocks[ix], model.states[ix]);
    let title = &titles[side];
    let mut list = vec![action(
        format!("Accept {title}"),
        format!("Accept {title} in the result document."),
        Act::Set(state.with(side, true, false)),
    )];
    if block.can_combine() {
        let both = State::Both {
            first: side,
            smart: true,
        };
        list.push(action(
            if block.ordered() {
                format!("Accept Combination ({title} First)")
            } else {
                "Accept Combination".into()
            },
            "Accept an automatic combination of both sides in the result document.".into(),
            Act::Set(both),
        ));
    }
    if !model.handled[ix][side] {
        list.push(action(
            "Ignore".into(),
            "Don't take this side of the conflict.".into(),
            Act::Ignore(side),
        ));
    }
    list
}

pub(super) fn of_result(model: &Model, ix: usize, titles: &[String; 2]) -> Vec<Action> {
    let state = model.states[ix];
    let sides = match state {
        State::Other => {
            return vec![
                note(
                    "Manual Resolution",
                    "This conflict has been resolved manually.",
                ),
                action(
                    "Reset to base".into(),
                    "Reset this conflict to the common ancestor of both the right and left changes."
                        .into(),
                    Act::Set(State::Base),
                ),
            ];
        }
        State::Base => {
            return vec![note(
                "No Changes Accepted",
                "The current resolution of this conflict equals the common ancestor of both the right and left changes.",
            )];
        }
        State::One(side) => vec![side],
        State::Both { first, .. } => vec![first, 1 - first],
    };
    let names: Vec<_> = sides.iter().map(|&side| titles[side].as_str()).collect();
    let mut list = vec![note(
        &names.join(" + "),
        "These changes are in the result document.",
    )];
    list.extend(sides.iter().map(|&side| {
        let title = &titles[side];
        action(
            format!("Remove {title}"),
            format!("Remove {title} from the result document."),
            Act::Set(state.with(side, false, false)),
        )
    }));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(list: Vec<Action>) -> Vec<String> {
        list.into_iter().map(|action| action.text).collect()
    }

    #[test]
    fn the_rows_offer_what_is_left_to_do() {
        let titles = ["Incoming".to_owned(), "Current".to_owned()];
        let mut model = Model::new(
            "a\nb c\nd\ne\n".into(),
            ["a\nB c\nd\nE\n".into(), "a\nb C\nd\ne\n".into()],
        );
        let left = |model: &Model| texts(of_side(model, 0, 0, &titles));
        let result = |model: &Model| texts(of_result(model, 0, &titles));
        assert_eq!(
            left(&model),
            ["Accept Incoming", "Accept Combination", "Ignore"]
        );
        assert_eq!(result(&model), ["No Changes Accepted"]);
        // Only the left side has changed the second place, and that is taken.
        assert!(of_side(&model, 1, 0, &titles).is_empty());
        assert!(!has(&model, 1, 1));
        model.set(&[(0, State::One(1))]);
        assert_eq!(left(&model), ["Accept Incoming", "Accept Combination"]);
        assert_eq!(result(&model), ["Current", "Remove Current"]);
        model.set(&[(0, State::One(1).toggle(0))]);
        assert_eq!(model.result.raw(), "a\nB C\nd\nE\n");
        assert_eq!(
            result(&model),
            ["Current + Incoming", "Remove Current", "Remove Incoming"]
        );
        model.edited("a\nmine\nd\nE\n".into(), false);
        assert!(left(&model).is_empty());
        assert_eq!(result(&model), ["Manual Resolution", "Reset to base"]);
    }

    #[test]
    fn lines_added_by_both_sides_have_an_order() {
        let titles = ["Incoming".to_owned(), "Current".to_owned()];
        let model = Model::new("a\nz\n".into(), ["a\n1\nz\n".into(), "a\n2\nz\n".into()]);
        for (side, title) in titles.iter().enumerate() {
            let own = texts(of_side(&model, 0, side, &titles));
            assert_eq!(own[1], format!("Accept Combination ({title} First)"));
        }
    }
}
