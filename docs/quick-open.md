# Quick Open and the Command Palette

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl** and **⌥** for **Alt**. The settings below are also in Settings.

Press **Ctrl+P** to go to a file and **Ctrl+Shift+P** to run a command. Both open the same list. The start of the text decides what it shows. Type `?` to see all choices.

| Start with | To |
| --- | --- |
| nothing | Go to a file |
| `>` | Run a command |
| `%` | Search the text of all files |
| `:` | Go to a line and column |
| `::` | Go to a character of the file |
| `@` or `@:` | Go to a symbol of the editor, or list them by category |
| `#` | Go to a symbol of the workspace |
| `edt `, `edt active `, `edt mru ` | Switch to [an open editor](tabs.md#switch-tabs) |
| `term ` | Switch to a terminal or open a new one |
| `view ` | Open a view |
| `debug `, `task ` | Start debugging or run a task |
| `ext `, `ext install ` | Manage or find extensions |
| `issue ` | [Report an issue](developer-tools.md#report-a-problem) about Code GPUI or one of your extensions |

## Go to a file

Files that you opened recently come first, also after a restart. Type letters of the name in order, such as `qo` for `quick_open.rs`. A match in the name counts more than one in the folder. Add a folder or a second word to narrow the list. Put text in quotes to find it without gaps, also with blanks in it.

Add a place after the name:

- `main.rs:12:3` or `main.rs(12,3)` opens the file at a line and column.
- `main.rs@render` lists the symbols of that file.

Type a whole path, or one that starts with `~/`, to open a file outside the workspace.

| Key in the list | Action |
| --- | --- |
| Enter | Open the file |
| Ctrl+Enter | Open it and keep its tab |
| Alt+Enter | Open it to the side |
| → at the end of the text, or a middle click | Open it and leave the list on screen |
| Alt+↓ and Alt+↑ | Go to the next or previous group |
| Ctrl+Home and Ctrl+End | Go to the first or last row |
| Ctrl+Space | Show all of a long row, or what an extension says about it |
| Escape | Close the list |

On macOS **⌘↓** and **⌘↑** move between groups.

Hold **Ctrl** and press **P** again to move through the list. Release **Ctrl** to open the chosen file.

The button at the end of a recent file removes it from the history. A dot is in its place while the file has changes that you haven't saved, and becomes the button under the mouse. The other button opens the file to the side, or below if `workbench.editor.openSideBySideDirection` is `down`. **Clear Editor History** removes all of them after a question.

## Run a command

Commands that you used recently come first, and other windows see them too. The gear at the end of a row changes its shortcut. The other button removes the command from the history. **Clear Command History** removes all of them.

If the words are in another order or only some of them fit, look under **similar commands**.

## Search text

Type `%` and a text to see the first matches while you type. The active file comes first. Each match is shown in the editor as you move through the list. Press **Escape** to go back to where you were.

The list has up to 30 files with ten matches each. Choose **See More Files** or the button in a row to open the [Search view](search.md) with the same text.

## Go to a line, character or symbol

The editor scrolls along while you type `:` and a number or choose a symbol. A negative number counts from the end. Enter a column after a comma or another colon, such as `:12:3`.

Symbols that fit best come first. After a space, type a part of the class or, for the workspace, of the path: `@open Editor` finds `open` in `Editor`, and `#open src/file` the one in that folder. `@:` puts the symbols of a file into groups such as **functions (2)**.

`::` counts characters from one. The button in the row switches to counting from zero.

## Change the list

Run **Align Quick Input Center** to show the list lower in the window, or **Align Quick Input Top** to move it back. All windows remember this.

You can give the keys inside the list another shortcut in Keyboard Shortcuts. Search for `quickInput` there. In a `when` clause, use names such as `inQuickOpen`, `inFilesPicker` or `inCommandsPicker` to limit a shortcut to one list.

## Settings

| Setting | Effect |
| --- | --- |
| `search.quickOpen.includeHistory` | Set to `false` to leave recent files out of the results |
| `search.quickOpen.history.filterSortOrder` | Sort recent files by how well they match or by `recency` |
| `search.quickOpen.includeSymbols` | List symbols of the workspace among the files. The best match is on top |
| `workbench.editor.enablePreviewFromQuickOpen` | Open files in a preview tab |
| `workbench.commandPalette.history` | Remember this many commands. Zero turns the history off |
| `workbench.commandPalette.experimental.suggestCommands` | Set to `true` to list commands that many people need below the ones that you used |
| `workbench.quickOpen.preserveInput`, `workbench.commandPalette.preserveInput`, `search.quickAccess.preserveInput` | Start with the text that you used last |
| `workbench.quickOpen.closeOnFocusLost` | Set to `false` to keep the list open when you click elsewhere |

Asking Copilot from the list is not part of this editor.
