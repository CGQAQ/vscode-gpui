# Find and replace in a file

Shortcuts are for Windows and Linux unless noted. To search all files of a folder, see [Search in files](search.md).

Press **Ctrl+F** to find, or **Ctrl+H** to replace. On macOS press **⌘F** or **⌥⌘F**. The find box opens at the top right of the editor. It starts with the text you selected or the word at the cursor, and goes to the first match while you type. It works in files, untitled files, separate windows and Output, and stays open when you switch to another tab.

The box shows which match you are at and how many there are. The scroll bar and the minimap mark all of them.

| Key | On macOS | Action |
| --- | --- | --- |
| Enter, F3 | Enter, F3, ⌘G | Go to the next match |
| Shift+Enter, Shift+F3 | ⇧Enter, ⇧F3, ⇧⌘G | Go to the previous match |
| Ctrl+F3, Ctrl+Shift+F3 | ⌘F3, ⇧⌘F3 | Find the selected text or the word at the cursor, forwards or backwards |
| Alt+C | ⌥⌘C | Match upper and lower case |
| Alt+W | ⌥⌘W | Match whole words |
| Alt+R | ⌥⌘R | Use a regular expression |
| Alt+L | ⌥⌘L | Search only in the selected text |
| Alt+Enter | ⌥Enter | Select all matches |
| ↑ and ↓ | ↑ and ↓ | Go through earlier texts |
| Ctrl+Enter | ⌘Enter in the first field | Add a line to the text |
| Escape | Escape | Close the box and return to the text |

F3 also works while the box is closed. **Go to Match…** in the Command Palette asks for the number of a match while the box is open. A negative number counts from the end.

## Replace

Press **Tab** to go from the first field to the second one, and **Shift+Tab** to go back. In the second one, **Enter** replaces the match that is selected and goes to the next. **Ctrl+Alt+Enter**, or **⌘Enter** on macOS, replaces all of them. One undo takes that back.

**Alt+P**, or **⌥⌘P** on macOS, keeps the case of the replaced text. `foo`, `Foo` and `FOO` then become `dog`, `Dog` and `DOG`.

## Use the buttons with the keyboard

**Tab** goes on from the fields to the options and the buttons: **Match Case**, **Match Whole Word**, **Use Regular Expression**, **Preserve Case**, the arrows, **Find in Selection** and **Close**, then **Replace** and **Replace All**. After the last one it goes to the text. **Shift+Tab** goes back, and from the first field to the arrow that opens the second one. **Enter** or **Space** presses a button, and the keyboard stays there. The other keys of the box work there, too.

## Regular expressions

Expressions are those of JavaScript, as in VS Code. `^` and `$` stand for the start and the end of a line. A search stays inside one line unless the expression contains `\n`.

In the replacement, `$1` stands for the text of the first group and `$&` for the whole match. `\n` is a line break and `\t` a tab. `\u$1` starts the group with a capital letter and `\l$1` with a small one. `\U$1` and `\L$1` change all of its letters.

## Search in a part of the file

Select some text and press **Alt+L**, or click the button with the lines. The box then finds and replaces only there, and the editor marks these lines. If you select several lines, all of each line counts. Press the key again to search everywhere.

## Settings

Search for **Find** in Settings. You can also choose all of these for one language.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.find.seedSearchStringFromSelection` | `always` | Starts with the selected text or the word at the cursor. `selection` ignores the word, `never` keeps the last text. |
| `editor.find.findOnType` | `true` | Searches while you type. Otherwise press Enter. |
| `editor.find.cursorMoveOnType` | `true` | Goes to the first match while you type |
| `editor.find.autoFindInSelection` | `never` | `always` searches only in the selected text when the box opens. `multiline` does this for more than one line. |
| `editor.find.loop` | `true` | Goes on from the other end after the last match |
| `editor.find.closeOnResult` | `false` | Closes the box when you go to a match from it |
| `editor.find.addExtraSpaceOnTop` | `true` | Lets you scroll the first lines out from under the box |
| `editor.find.globalFindClipboard` | `false` | On macOS, shares the text in the box with other apps. Go to Next Match then finds what you searched for there. |
| `editor.find.history` | `workspace` | Keeps your searches for the next session. `never` forgets them. |
| `editor.find.replaceHistory` | `workspace` | Does the same for replacements |

Extensions and [keyboard shortcuts](shortcuts.md) can run `editor.actions.findWithArgs` with a text and options.

## Limits

- The box counts and marks up to 19,999 matches, and says so when you rest the mouse on the number. **Replace All** covers the rest, too. **Select All Matches** stops at the number of cursors in `editor.multiCursorLimit`.
- A search ends after two seconds if a regular expression takes that long. **Replace All** then changes nothing and says so.
- In a [comparison](comparisons.md#select-copy-and-find-text), Find looks through the side with the cursor. Notebook cells have a simpler find box.
