# Changed lines

A mark beside the text shows each line that differs from the last staged or committed version of a file. A bar stands for new or changed lines, a triangle for lines that are gone. The same colors appear in the scroll bar and in the minimap.

Marks move with the text while you type and follow a moment later when the comparison is done.

## Compare a change

Click a mark, or press Alt+F3. The old and new lines of that change open below it, with a few lines around them. The title counts the changes in the file.

| Key | What it does |
| --- | --- |
| Alt+F3 | Goes to the next change and opens it |
| Shift+Alt+F3 | Goes to the previous change |
| Ctrl+K F2 (⌘K F2 on macOS) | Moves the cursor into the comparison and back to the text |
| Escape or Shift+Escape | Closes the comparison |

After the last change the first one follows. Click the mark again to close its comparison. You can go on typing above and below while it is open. It keeps its place and shows what you type.

The buttons in its title stage or undo only this change:

- **Stage Change** adds it to the next commit, also if the file is not saved. This needs a Git repository that Code GPUI reads itself. Changes from an extension for source control have no such button.
- **Revert Change** puts the old lines back and saves the file. Ctrl+Z (⌘Z) brings your lines back.

The text in the comparison can be selected and copied, but not edited.

**Go to Next Change** and **Go to Previous Change** move the cursor without opening anything.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.diffDecorations` | `all` | Where changes are marked: `gutter` only beside the text, `overview` only in the scroll bar, `minimap` only there, `none` nowhere |
| `scm.diffDecorationsGutterWidth` | `3` | Width of the bars in pixels, from 1 to 5 |
| `scm.diffDecorationsGutterVisibility` | `always` | `hover` shows the marks only while the mouse is beside the text |
| `scm.diffDecorationsGutterAction` | `diff` | `none` makes a click on a mark do nothing |
| `scm.diffDecorationsGutterPattern` | `{"added": false, "modified": true}` | Draws bars with stripes, for new and for changed lines |
| `scm.diffDecorationsIgnoreTrimWhitespace` | `false` | `true` ignores spaces at the start and end of lines. `inherit` does what `diffEditor.ignoreTrimWhitespace` says. |
