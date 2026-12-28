# Selections and the mouse

Select text, columns or whole lines, move text by dragging it, and see where the same text appears again. The settings below apply to files, comparisons, separate windows and notebook cells. You can also choose them for one language.

## Select with the mouse

| Do this | To |
| --- | --- |
| Double-click a word | Select it |
| Double-click beside a bracket or a quote | Select the text inside |
| Click three times | Select the line |
| Click four times | Select everything |
| Click or drag line numbers | Select whole lines |
| Shift+click a line number | Select all lines up to it |
| Alt+click a line number | Add the line to your selections |

Set `editor.doubleClickSelectsBlock` to `false` if a double-click should always select a word.

Press **Escape** to end a selection. The cursor stays where it is.

## Move and copy text

Drag selected text to another place, also in the same line. Hold Ctrl when you let go to make a copy, or Option on macOS. Press Esc to cancel. One undo takes the move back.

You can let go in another editor, too: in another group, the other half of a split editor, a cell of a notebook or another window. A dotted mark shows where the text goes. The editor scrolls while the mouse is near its upper or lower edge. If two files changed, Undo asks whether to take the change back in both.

Nothing happens if you let go beside the editors or in a file that you can't change.

On Windows, text can also go to other programs and come from there. Drag selected text out of the window to leave a copy in another program. It stays in the file. Text that you drag here goes to the mark, and you can [choose what becomes of it](copying.md#drop-text-of-another-program).

Set `editor.dragAndDrop` to `false` to start a new selection there instead.

## Select columns

Drag with the middle mouse button to select the same columns in several lines. You can also hold Shift and Alt while you drag. On Linux, the middle button [pastes the text you selected last](copying.md#paste-what-is-selected-on-linux).

**Selection → Column Selection Mode** does this with the left button and with Shift and the arrow, Page Up and Page Down keys. The status bar shows **Column Selection** while the mode is on. Click it to turn the mode off. It stores its state in `editor.columnSelection`.

## Add cursors

Hold Alt and click to add a cursor. Choose **Selection → Switch to Ctrl+Click for Multi-Cursor** if you prefer Ctrl, or Cmd on macOS. The same entry switches back. Alt and a click then open links and go to definitions. The setting is `editor.multiCursorModifier`.

Ctrl+D adds the next place with the selected text, and Ctrl+Shift+L adds all of them. If nothing is selected, both look for the whole word at the cursor. If several cursors are in different words, Ctrl+D selects these words first. Esc goes back to the first selection.

**Selection → Add Cursor Above** and **Add Cursor Below** add a cursor or selection beside each one you have. **Add Cursors to Line Ends** puts one at the end of each selected line.

A message appears if a file would get more than 10,000 cursors. `editor.multiCursorLimit` changes that number.

## Choose what the middle button does

| Setting | Value | A middle click |
| --- | --- | --- |
| `editor.mouseMiddleClickAction` | `default` | Selects columns |
| | `openLink` | Opens the link under the mouse |
| | `ctrlLeftClick` | Does the same as Ctrl and a left click |
| `editor.scrollOnMiddleClick` | `true` | Scrolls towards the mouse until you click again or press a key |

## See the same text elsewhere

When you select text, the editor marks other places that contain it. The scroll bar shows them, too.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.selectionHighlight` | `true` | Marks these places |
| `editor.selectionHighlightMaxLength` | `200` | Ignores longer selections. `0` has no limit. |
| `editor.selectionHighlightMultiline` | `false` | Also marks text with more than one line |
| `editor.selectedTextMatchMode` | `findOptions` | Compares text like the [find box](find.md) does. `caseSensitive` and `caseInsensitive` do not depend on it. |

The last setting also applies to Ctrl+D and the other commands that add occurrences.

Set `editor.roundedSelection` to `false` for selections with square corners. Themes can set the colors of selections, of the same text elsewhere and of the text you search for.

## Expand a selection

**Expand Selection** takes in more code each time, starting with a part of a word, such as `foo` in `fooBar`. In a language that no extension knows better, it goes from one pair of brackets to the next. With several cursors, each selection grows. Set `editor.smartSelect.selectSubwords` to `false` to start with the word. Set `editor.smartSelect.selectLeadingAndTrailingWhitespace` to `false` to skip the step that adds the space around lines.

## Languages without spaces

Japanese, Chinese or Thai text has no spaces between words. Name the languages that you write, so that commands such as **Ctrl+→** and **Ctrl+Backspace** (**⌥→** and **⌥⌫** on macOS) stop at each word:

```json
"editor.wordSegmenterLocales": ["ja"]
```

A double-click still selects everything between two spaces or signs.

## Limits

- The marks for the same text do not appear in files over 20 MB, and an editor shows at most 999 of them.
- On macOS and Linux, text can't be dragged to another program or from there.
- Text of another program goes into editors only, not into input boxes.
- Between windows with different folders, each file has its own undo step.
- On Linux with Wayland, text can't be dragged to another window, because programs don't learn where their windows are.
- In a side of a [comparison](comparisons.md) that you can only read, selected text can't be dragged. A list of several files has no marks beside its scroll bar.
