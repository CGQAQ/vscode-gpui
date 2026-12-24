# Lists and trees

Explorer, Open Editors, Outline, Timeline, Search, Problems, Comments, Testing and the trees of extensions share the keys and the click settings on this page.

## Use the keyboard

Click a row or move to the list with F6 first. On macOS, use Cmd where this table says Ctrl.

| Key | Action |
| --- | --- |
| ↑ and ↓ | Go to the previous or next row |
| Page Up and Page Down, Home and End | Go up or down by a page, or to the first or last row |
| → | Open a folder, or go to its first row |
| ← | Close a folder, or go to the folder that a row is in |
| Enter | Open the row |
| Space | Open or close a folder. In other rows, open it and keep the keyboard in the list |
| Shift+↑ and Shift+↓ | Select more rows |
| Ctrl+A | Select all rows |
| Ctrl+Shift+Enter | Add the row to the selection, or take it out |
| Menu key or Shift+F10 | Open the menu of a right click for the row |
| Ctrl+← | Close all folders |
| Ctrl+↑ and Ctrl+↓ | Scroll without moving to another row. In Explorer these keys move without selecting |
| Alt+↑, Alt+↓, Alt+Home and Alt+End | Go to rows that a search in the list does not match, too |

You can select several rows in Explorer, Search and Timeline, and in trees of extensions that allow it. In Explorer, Open Editors, Outline and the trees of extensions, type the first letters of a name to go to it.

The menu keys also work for changes, repositories and commits in Source Control, test results, the list of terminals, extensions, the cells of a notebook, the Debug Console, and variables, watched values, breakpoints and the call stack in Run and Debug. In Explorer without a selected file, they open the menu of the folder.

A thin border shows the row that the keyboard is on when that row isn't the only selected one.

### Change the keys

Every key above belongs to a command whose name starts with `list.`, such as `list.focusDown`. The command palette leaves them out, but you can give them other keys in **Preferences: Open Keyboard Shortcuts**. These commands have no key at first:

| Command | Action |
| --- | --- |
| `list.focusParent` | Go to the folder that a row is in |
| `list.collapseAllToFocus` | Close everything inside the folder you are on |
| `list.selectAndPreserveFocus` | Open the row and keep the keyboard in the list |
| `list.clear` | Select one row instead of several. The second time, select none |

Extensions can run these commands too. They apply to the list that has the keyboard.

## Choose what a click does

| Setting | Values |
| --- | --- |
| `workbench.list.openMode` | `singleClick` opens the row you click. `doubleClick` only selects it and waits for a double click. |
| `workbench.tree.expandMode` | `singleClick` opens a folder with a click on its name. `doubleClick` waits for a double click. The arrow in front of the name always needs one click. |
| `workbench.list.multiSelectModifier` | `ctrlCmd` adds a row to the selection with Ctrl, or Cmd on macOS. `alt` does that with Alt. In Explorer and Search, the other key opens a file to the side. |

The lists in Source Control keep their own click behavior.
