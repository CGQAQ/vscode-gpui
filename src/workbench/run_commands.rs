//! `runCommands`: one key for several commands. Each one starts when the one
//! before it is done. The first one that fails ends the list.
use super::*;
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
};

pub(super) const RUN: &str = "runCommands";
const WRONG: &str = "'runCommands' has received an argument with incorrect type. Please, review the argument passed to the command.";
const EMPTY: &str = "'runCommands' has not received commands to run. Did you forget to pass commands in the 'runCommands' argument?";

#[derive(Clone, Debug, PartialEq)]
struct Step {
    id: String,
    args: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Runs {
    last: u64,
    /// What the host still has to do before the rest of a list.
    waiting: HashMap<u64, VecDeque<Step>>,
    /// The number and the arguments of the command that starts now, in case
    /// the host has it.
    starting: Cell<Option<(u64, Vec<Value>)>>,
}

/// The commands of a list, unless something else is in it.
fn steps(arg: &Value) -> Option<VecDeque<Step>> {
    let step = |item: &Value| {
        let id = item.as_str().or_else(|| item["command"].as_str())?;
        let args = match item.get("args") {
            None => vec![],
            Some(Value::Array(args)) => args.clone(),
            Some(arg) => vec![arg.clone()],
        };
        Some(Step {
            id: id.to_owned(),
            args,
        })
    };
    arg["commands"].as_array()?.iter().map(step).collect()
}

impl Runs {
    /// The host tells when it is done with a command that has a number.
    pub fn numbered(&self, mut event: Value) -> Value {
        let Some((run, args)) = self.starting.take() else {
            return event;
        };
        if event["type"] != "command" {
            self.starting.set(Some((run, args)));
            return event;
        }
        event["run"] = json!(run);
        if !args.is_empty() {
            event["args"] = json!(args);
        }
        event
    }
}

impl Workbench {
    pub(super) fn run_commands(&mut self, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(steps) = self.command_steps(arg, cx) {
            self.run_steps(steps, w, cx);
        }
    }

    fn command_steps(&mut self, arg: &Value, cx: &mut Context<Self>) -> Option<VecDeque<Step>> {
        let steps = steps(arg);
        match &steps {
            None => self.message("error", WRONG, cx),
            Some(steps) if steps.is_empty() => self.message("warn", EMPTY, cx),
            Some(_) => {}
        }
        steps
    }

    fn run_steps(&mut self, mut steps: VecDeque<Step>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Step { id, args }) = steps.pop_front() else {
            return;
        };
        let arg = args.first().cloned();
        if id == RUN {
            // A list in a list comes before the rest.
            let inner = self.command_steps(arg.as_ref().unwrap_or(&Value::Null), cx);
            for step in inner.unwrap_or_default().into_iter().rev() {
                steps.push_front(step);
            }
            return self.run_steps(steps, w, cx);
        }
        self.runs.last += 1;
        let run = self.runs.last;
        self.runs.starting.set(Some((run, args)));
        let focus = self.binding_focus(w, cx);
        self.run_rule(&id, arg, true, focus, w, cx);
        if self.runs.starting.take().is_none() {
            self.runs.waiting.insert(run, steps);
        } else if !steps.is_empty() {
            // Some commands act a moment later, through the element with the keyboard.
            cx.defer_here(w, |app, w, cx| app.run_steps(steps, w, cx));
        }
    }

    /// The host is done with a command.
    pub(super) fn command_ran(
        &mut self,
        run: u64,
        error: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let steps = self.runs.waiting.remove(&run);
        match (error, steps) {
            (Some(error), _) => self.message("error", error, cx),
            (None, Some(steps)) => self.run_steps(steps, w, cx),
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_command_for_the_host_gets_the_number() {
        let runs = Runs::default();
        let command = json!({"type": "command", "id": "a", "args": [1]});
        assert_eq!(runs.numbered(command.clone()), command);
        runs.starting.set(Some((3, vec![json!(1), json!(2)])));
        let other = json!({"type": "blur"});
        assert_eq!(runs.numbered(other.clone()), other);
        assert_eq!(
            runs.numbered(command.clone()),
            json!({"type": "command", "id": "a", "args": [1, 2], "run": 3})
        );
        assert_eq!(runs.numbered(command.clone()), command);
    }

    #[test]
    fn a_list_has_names_and_arguments() {
        let list = json!({"commands": [
            "a", {"command": "b"}, {"command": "c", "args": 1}, {"command": "d", "args": [1, [2]]}
        ]});
        let step = |id: &str, args: Vec<Value>| Step {
            id: id.into(),
            args,
        };
        assert_eq!(
            steps(&list).unwrap(),
            [
                step("a", vec![]),
                step("b", vec![]),
                step("c", vec![json!(1)]),
                step("d", vec![json!(1), json!([2])]),
            ]
        );
        assert_eq!(steps(&json!({"commands": []})), Some(VecDeque::new()));
        for wrong in [
            json!(null),
            json!([]),
            json!({"commands": "a"}),
            json!({"commands": ["a", 1]}),
            json!({"commands": [{"args": 1}]}),
        ] {
            assert_eq!(steps(&wrong), None, "{wrong}");
        }
    }
}
