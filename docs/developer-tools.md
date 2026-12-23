# Tools for extension authors

These commands explain what the editor does. They are in the Command Palette, and their names start with **Developer**.

## Find out why text has its color

**Developer: Inspect Editor Tokens and Scopes** opens a card at the cursor. It moves along with the cursor. Run the command again or press Escape to close it.

| Part | What it says |
| --- | --- |
| The first lines | The language, the kind of token, both colors, their contrast and the font style |
| Semantic token | The type and modifiers that an extension gave to this word |
| TextMate | The scopes, with the innermost first, and the rule of the theme that fits them |
| Tree-sitter | The nodes of the parser around the cursor and the name of the color |

Code GPUI colors most languages with Tree-sitter. The scopes are still there for them, so you can write rules for a theme. A language without any parser only says so.

## See what conditions can ask for

**Developer: Inspect Context Keys** waits for a click. A red area shows which part of the window is under the mouse. After the click, the log lists every name that a `when` condition can use there, with its value. That includes the names that extensions set. Press Escape to leave without a choice.

## Find out what a key does

**Developer: Toggle Keyboard Shortcuts Troubleshooting** writes a few lines to the log for each key: how many shortcuts have it, which one wins, under which condition, and whether it comes from you, an extension or Code GPUI. A red frame shows what had the keyboard. Run the command again to stop.

The arrow keys in a tree or a field belong to no shortcut. The log then says that nothing was found.

## Show keys in a recording

**Developer: Toggle Screencast Mode** shows the keys you press and the names of their commands in a strip over the window. A circle marks the mouse while a button is down.

| Setting | Default | What it does |
| --- | --- | --- |
| `screencastMode.keyboardOptions` | see below | What the strip shows |
| `screencastMode.keyboardOverlayTimeout` | `800` | How long it stays, from 500 to 5000 ms |
| `screencastMode.fontSize` | `56` | The size of the text, from 20 to 100 pixels |
| `screencastMode.verticalOffset` | `20` | The space below the strip, from 0 to 90 percent of the window |
| `screencastMode.mouseIndicatorColor` | `#FF0000` | The color of the circle |
| `screencastMode.mouseIndicatorSize` | `20` | Its size, from 20 to 100 pixels |

`screencastMode.keyboardOptions` has these names:

- `showKeys` shows every key.
- `showKeybindings` shows the keys of commands, also without `showKeys`.
- `showCommands` shows the names of commands.
- `showCommandGroups` puts the group in front, as in *View: Zoom In*. It is off unless you turn it on.
- `showSingleEditorCursorMoves` shows the arrow keys in an editor.

The strip covers the main window. Editors in a window of their own have none.

## Look at stored data

**Developer: Log Storage Database Contents** lists the files in which Code GPUI keeps something for your profile, and the names under which extensions keep values. The log has the size of each value but never the value itself, because it can be private.

**Developer: Log Working Copies** lists the open files. A dot marks those with changes. Below are the files whose changes are in the recovery file.

## Measure the start

**Developer: Startup Performance** opens a report: how long the window and the extension host took to start, and how long each extension took to load and to activate. Copy it from there. It is a document that you cannot change.
