//! What the playground says, and the code to practice on.
use super::*;
use empty_view::Line;

pub(in crate::workbench) struct Section {
    pub title: &'static str,
    /// For the list at the top.
    pub about: &'static str,
    /// Lines as in Markdown. `{command}` stands for the key of a command, and
    /// `{click}` for the click that adds a cursor.
    pub text: &'static str,
    pub tip: &'static str,
    /// The end tells languages what it is.
    pub name: &'static str,
    pub language: &'static str,
    pub code: &'static str,
}

pub(in crate::workbench) const SECTIONS: &[Section] = &[
    Section {
        title: "Several cursors",
        about: "change many places at once",
        text: "Add a cursor below with {editor.action.insertCursorBelow} or above with {editor.action.insertCursorAbove}, or anywhere with {click}. Then type.
Put the cursor into `color` and use {editor.action.addSelectionToNextFindMatch} to select the word, and again to also select the next one. With {editor.action.selectHighlights}, you select all of them.",
        tip: "Escape goes back to one cursor.",
        name: "cursors.css",
        language: "css",
        code: ".button { color: #ffffff; background: #3366cc; }
.button:hover { color: #ffffff; background: #5588ee; }
.button:active { color: #ffffff; background: #224488; }
",
    },
    Section {
        title: "Suggestions",
        about: "see what fits here",
        text: "Put the cursor behind the dot and use {editor.action.triggerSuggest}. The list shows what an array can do. Type to make it shorter, and press Enter to take one.
Use {editor.action.triggerParameterHints} between the parentheses of a call to see what belongs there.",
        tip: "JavaScript and TypeScript work from the start. [Extensions](command:workbench.view.extensions) bring other languages.",
        name: "suggestions.js",
        language: "javascript",
        code: "const main = document.querySelector('main');
const people = ['Ada', 'Grace', 'Linus'];

people.
",
    },
    Section {
        title: "Whole lines",
        about: "move, copy and delete them",
        text: "Move a line down or up with {editor.action.moveLinesDownAction} and {editor.action.moveLinesUpAction}.
Copy it with {editor.action.copyLinesDownAction} and {editor.action.copyLinesUpAction}, and delete it with {editor.action.deleteLines}. You don't have to select anything.",
        tip: "Lines become comments and back with {editor.action.commentLine}.",
        name: "lines.json",
        language: "json",
        code: "{
  \"first\": \"Monday\",
  \"second\": \"Tuesday\",
  \"third\": \"Wednesday\"
}
",
    },
    Section {
        title: "New names",
        about: "rename something everywhere",
        text: "Put the cursor into `total` and use {editor.action.rename}. Type another name and press Enter. It changes in each place that uses it, in a project also in other files.",
        tip: "Point at `total` to read what it does. The text comes from the comment above it.",
        name: "names.js",
        language: "javascript",
        code: "/**
 * What several of the same thing cost.
 * @param {number} price What one of them costs
 * @param {number} amount How many there are
 */
function total(price, amount) {
  return price * amount;
}

console.log(total(2.5, 4));
console.log(total(10, 3));
",
    },
    Section {
        title: "Tidy code",
        about: "let the editor set spaces and lines",
        text: "Format the whole text with {editor.action.formatDocument}, or only what you select with {editor.action.formatSelection}.",
        tip: "With the setting `editor.formatOnSave`, it also happens when you save a file.",
        name: "tidy.js",
        language: "javascript",
        code: "const fruits = ['apple','pear',   'plum'];

for (const fruit of fruits){
        if (fruit.length>4){
    console.log( fruit )
  }
}
",
    },
    Section {
        title: "Folding",
        about: "hide what you don't need now",
        text: "Fold the part with the cursor with {editor.fold}, and open it again with {editor.unfold}. The arrows beside the line numbers do the same.",
        tip: "Fold everything with {editor.foldAll}, and open everything with {editor.unfoldAll}.",
        name: "folding.html",
        language: "html",
        code: "<article>
  <header>
    <h1>Today</h1>
  </header>
  <ul>
    <li>Write</li>
    <li>Test</li>
  </ul>
</article>
",
    },
    Section {
        title: "Errors",
        about: "find mistakes while you type",
        text: "Click into the code, and mistakes get a wavy line. Go from one to the next with {editor.action.marker.next} to read what is wrong, and repair this code.",
        tip: "[Problems](command:workbench.actions.view.problems) lists what is wrong in your files.",
        name: "errors.js",
        language: "javascript",
        code: "const numbers = [1, 2, 3;

function sum(values {
  return values.reduce((a, b) => a + b, 0);
}

console.log(sum(numbers);
",
    },
    Section {
        title: "Emmet",
        about: "write HTML in short",
        text: "Put the cursor at the end of the line, use {editor.action.triggerSuggest} and press Enter. The short form becomes a list with five items.
The command `Emmet: Expand Abbreviation` does the same.",
        tip: "Emmet also knows short forms for CSS, such as `m10` for a margin.",
        name: "emmet.html",
        language: "html",
        code: "ul>li.item*5",
    },
    Section {
        title: "Types in JavaScript",
        about: "find more mistakes",
        text: "The first line turns on the checks of TypeScript. Click into the code, and they see that `count` was a number. Delete that line, and the wavy line goes too.",
        tip: "The setting `js/ts.implicitProjectConfig.checkJs` turns the checks on for all files.",
        name: "types.js",
        language: "javascript",
        code: "// @ts-check

let count = 1;
count = 'two';
",
    },
];

/// The lines of a text with what `key` says about the commands in it.
pub(in crate::workbench) fn words(text: &str, key: impl Fn(&str) -> String) -> Vec<Line> {
    let mut found = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{')
        && let Some((id, after)) = after.split_once('}')
    {
        found.push_str(before);
        found.push_str(&key(id));
        rest = after;
    }
    found.push_str(rest);
    walkthroughs::lines(&found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{host::StatusPart, workbench::empty_view::Look};
    use menus::user::canonical;

    #[test]
    fn keys_take_the_place_of_commands() {
        let found = words("Press {a.b} for `x`.\n{c}", |id| format!("`{id}`"));
        let line = |line: &Line| {
            let nodes = line.nodes.iter().map(|node| {
                let StatusPart::Text { text } = &node.parts[0] else {
                    unreachable!()
                };
                (text.clone(), node.look)
            });
            nodes.collect::<Vec<_>>()
        };
        let code = Some(Look::Code);
        assert_eq!(
            line(&found[0]),
            [
                ("Press ".into(), None),
                ("a.b".into(), code),
                (" for ".into(), None),
                ("x".into(), code),
                (".".into(), None)
            ]
        );
        assert_eq!(line(&found[1]), [("c".into(), code)]);
    }

    #[test]
    fn every_command_of_the_playground_exists() {
        let known = |id: &str| COMMANDS.iter().any(|entry| entry.0 == canonical(id));
        let mut names = std::collections::BTreeSet::new();
        for section in SECTIONS {
            assert!(names.insert(section.name));
            for text in [section.text, section.tip] {
                let seen = std::cell::RefCell::new(vec![]);
                let lines = words(text, |id| {
                    seen.borrow_mut().push(id.to_owned());
                    id.to_owned()
                });
                for id in seen.take().iter().filter(|id| *id != "click") {
                    assert!(known(id), "{id}");
                }
                let links = lines.iter().flat_map(|line| &line.nodes);
                for link in links.filter_map(|node| node.href.as_deref()) {
                    let id = link.strip_prefix("command:").unwrap();
                    assert!(known(id), "{id}");
                }
            }
        }
    }
}
