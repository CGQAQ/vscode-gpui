# Copy and paste

Copy a line without selecting it, give every cursor its own text, and paste columns as columns. The settings below apply to files, separate windows and notebook cells, except where noted. You can also choose them for one language.

## Copy and cut lines

If nothing is selected, **Copy** and **Cut** take the whole line. **Paste** then puts it above the line with the cursor, and the cursor stays where it is. If text is selected, the line replaces that text.

Set `editor.emptySelectionClipboard` to `false` to copy and cut only selected text.

## Copy with colors

Code that you copy brings its colors, font and background along. Programs that show formatted text, such as a mail or a document, use them. Editors still paste plain text. This also works in comparisons, separate windows and notebook cells.

Set `editor.copyWithSyntaxHighlighting` to `false` to copy only the text. **Copy with Syntax Highlighting** in the Command Palette copies the colors anyway.

There are no colors if you copy with several cursors, from a plain text file, or 65,536 letters or more at once. The command has no such limit for the length. On Linux, Code GPUI copies plain text only.

## Paste with several cursors

Copy with several cursors and paste with as many: each cursor gets its own part back. Text from another program works the same way if it has one line for each cursor. Otherwise, every cursor gets the full text.

Set `editor.multiCursorPaste` to `full` to always give every cursor the full text from another program.

## Paste columns

Text that you copied with a [column selection](selecting.md#select-columns) stays in columns. The first part goes to the cursor and the others go below it. Code GPUI adds spaces to short lines, so the text after the columns stays aligned. It adds lines at the end of the file if there are too few.

This needs one cursor and `editor.multiCursorPaste` set to `spread`, the default.

## Paste what is selected on Linux

On Linux, the text that you select in an editor is ready for the middle mouse button in every program. In an editor, that button puts the cursor there and pastes. **Paste Selection Clipboard** in the Command Palette pastes at the cursor. A selection above 65,536 letters stays out.

Set `editor.selectionClipboard` to `false` to turn this off. The middle button then selects columns, as on Windows and macOS.

## Indent pasted code

Set `editor.autoIndentOnPaste` to `true` to give pasted lines the indentation of the code around them. The lines keep their indentation relative to each other. This works with one cursor, if `editor.autoIndent` is `full` and the language has indentation rules.

Set `editor.autoIndentOnPasteWithinString` to `false` to leave text alone that you paste into a string.

## Format pasted code

Set `editor.formatOnPaste` to `true` to format pasted text with an extension that can format part of a file. If you have several of them, [choose a default](saving.md#choose-a-formatter). The rest of the file does not change. Undo removes the formatting first, then the text.

## Paste in another way

Extensions can know several ways to paste the same thing: as a link, with its imports, or as plain text. The first one is used, and a button appears below the text. Click it or press **Ctrl+.** (⌘. on macOS) to choose another way. The button hides when you type, move the cursor or press Escape.

If an extension needs more than half a second, a sign turns at the cursor. Click it to stop waiting and paste the plain text. If you type or move the cursor, the paste ends without a change. After a drop, a click on the sign inserts nothing.

You see the same button after you [drop a file into a text](#drop-files-into-a-text) with Shift. All of this also works in [cells of notebooks](notebooks.md#paste-and-drop-in-cells).

| Setting | What it does |
| --- | --- |
| `editor.pasteAs.showPasteSelector` | Set to `never` to hide the button. |
| `editor.pasteAs.preferences` | Kinds of ways to prefer, such as `["text.updateImports"]`. The first one that an extension offers is used. |
| `editor.pasteAs.enabled` | Set to `false` to keep what you paste away from extensions. |

The last entry of the list opens your settings file with the cursor in the list of preferred kinds. **Configure Preferred Paste Action...** in the Command Palette does the same. **Configure Preferred Drop Action...** goes to `editor.dropIntoEditor.preferences`, which is the same for files that you drop. Save the file to use what you add.

## Paste files into a text

Copy files or folders in Explorer, or in another program, and paste them into a text to insert their paths. In the folder of the window you get the short path, such as `src/main.rs`. The button below the text also has the full path. In a Markdown file you get a link, or the picture. This works in cells of notebooks and with files on [another computer](remote.md) too.

A field that takes only text, such as the one for a search, and other programs get the full paths.

### Let extensions see what you paste

Links and images in [Markdown](markdown.md#paste-and-drop) work at once. Other extensions don't see your clipboard until you allow it:

- **Paste As...** asks once. It then lists what the extensions offer, the path of a file and **Insert Plain Text**. This takes up to 64 files with 16 MiB together, or an image of up to 16 MiB.
- **Toggle Automatic Extension Paste** lets extensions take part in every paste until the extension host restarts. They can also add something to what you copy. It works in saved files of a trusted folder, with text up to 1 MiB.

**Paste as Text** never asks an extension.

## Drop files into a text

Drop a file on an editor to open it, or at its edge to open it in a new group. Hold Shift while you drop to write something into the text: the path from the workspace, the full path, or what an extension makes of the file. This also works for files on [another computer](remote.md). The file has to be saved and the folder trusted.

| Setting | What it does |
| --- | --- |
| `editor.dropIntoEditor.enabled` | `false` always opens the files |
| `editor.dropIntoEditor.showDropSelector` | `never` hides the button with the other ways |
| `editor.dropIntoEditor.preferences` | Kinds to prefer, such as `uri.path.relative` |

You can drop 64 files at a time. Extensions read up to 16 MiB of them. Paths work for files of any size.

### Drop text of another program

On Windows and macOS, you can drag text from a browser or another program into an editor, without holding Shift. The settings above are for this as well. If `editor.dropIntoEditor.enabled` is `false`, editors take no text.

A link that you drop into a Markdown file stays a link. Extensions can offer other ways, for example for text with a format. Text over 1 MiB goes in as it is.

## Limits

- Like VS Code, indenting also moves the line in which the pasted text ends.
- Most other programs do not know which text is a column. They paste it as lines.
