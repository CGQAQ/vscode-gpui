# Lists and trees

Explorer, Open Editors, Outline, Timeline, Search, Source Control, Problems, Comments, Testing and the trees of extensions share the keys and the click settings on this page.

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
| Ctrl+K, Ctrl+I | Show the text that the mouse shows for the row, such as its full path. Escape hides it |
| Ctrl+↑ and Ctrl+↓ | Scroll without moving to another row. In Explorer these keys move without selecting |
| Alt+↑, Alt+↓, Alt+Home and Alt+End | Go to rows that a search in the list does not match, too |

You can select several rows in Explorer, Search and Timeline, and in trees of extensions that allow it.

In Open Editors, Testing and every tree with a [search field](#find-a-name-in-a-tree), type the first letters of a name to go to it. Set `workbench.list.typeNavigationMode` to `trigger` to do that only after **List: Trigger Type Navigation**.

The menu keys also work for changes, repositories and commits in Source Control, test results, the list of terminals, forwarded ports, extensions, the cells of a notebook, the Debug Console, and variables, watched values, breakpoints and the call stack in Run and Debug. In Explorer without a selected file, they open the menu of the folder.

A thin border shows the row that the keyboard is on when that row isn't the only selected one.

### Use the buttons of a row

Some rows have buttons at their end, such as **Stage Changes** in Source Control. The row that the keyboard is on shows them without the mouse. Tab goes from the list to its buttons, ← and → go from one to the next, and Enter or Space presses one. Escape goes back to the list. ↑, ↓ and all other keys do what they do in the list.

If a button takes its row away, or the list goes to another row by itself, the keyboard is back in the list. Tab then goes to the same button of the row that is chosen now.

This works in Open Editors, Search, Source Control and its graph, Testing, Test Results, Problems, Timeline, Extensions, call and type hierarchies, the lists of Run and Debug, the trees of extensions and the list of terminals.

### Change the keys

Every key above belongs to a command whose name starts with `list.`, such as `list.focusDown`. The command palette leaves them out, but you can give them other keys in **Preferences: Open Keyboard Shortcuts**. These commands have no key at first:

| Command | Action |
| --- | --- |
| `list.focusParent` | Go to the folder that a row is in |
| `list.collapseAllToFocus` | Close everything inside the folder you are on |
| `list.selectAndPreserveFocus` | Open the row and keep the keyboard in the list |
| `list.clear` | Select one row instead of several. The second time, select none |
| `list.scrollLeft` and `list.scrollRight` | Scroll to the side, with `workbench.list.horizontalScrolling` |
| `list.resizeColumn` | Set how wide a column of the [table of problems](problems.md) is |

Extensions can run these commands too. They apply to the list that has the keyboard.

## Drag rows

Rows of Explorer, Search, Problems and Source Control stand for files. Drag one to an editor, to an edge of one or between tabs to open it there. A match or a problem is selected in its file then. On a terminal, you get the path of the file. If you chose several rows in Explorer, Search or Problems, all of them go along.

A list scrolls while you hold something near its upper or lower end. To look into a closed folder in Explorer, or into a closed row of an extension's tree that takes what you drag, wait above it for half a second. Icons of views open in the same way, after a little longer.

Rows of an extension's tree that stand for files go to editors, tabs and terminals like the ones above. Some trees also take files. Drag them there from Explorer, or drag the tab of an editor.

## Find a name in a tree

Press **F3** or **Ctrl+Alt+F** (⌥⌘F on macOS) in a tree and type a part of a name. The keyboard goes to the first match, and the letters that match are colored. The field looks through the rows that the tree has, and Explorer also through [folders that are closed](explorer.md#search-for-a-name).

| Key | Action |
| --- | --- |
| Enter or ↓ | Go from the field to the tree |
| ↑ and ↓ in the tree | Go to the previous or next match |
| Escape | Close the field and show all rows |

The field has three buttons. **Filter** hides all rows without a match, except the ones around a match. **Fuzzy Match** also finds letters with others between them. **Close** does the same as Escape. The field keeps its text, so the next search starts with it.

While rows are hidden, Ctrl+A and Shift select only the rows that you see.

| Tree | What the search looks at |
| --- | --- |
| Explorer, Outline, breadcrumbs, trees of extensions | Names |
| Source Control | Names of groups, folders and files. In a list, also the path of a file |
| [Graph of commits](graph.md) | The message and the author of a commit, and the names of its files |
| Timeline | The title of a row |
| Refactor Preview | Names of files and groups |
| Variables, Watch, Call Stack, Breakpoints, Loaded Scripts | The text of a row, such as `count: 3` or `main.js:12` |
| Test Coverage | Names of folders, files and functions |
| [References](definitions.md) | Names of files, and the lines with a reference |
| [Changed files](comparisons.md#the-list-of-files) in one tab | Names |

As in VS Code, Search, Problems, Test Results, calls and types have no such field. Testing has a [filter](testing.md#filter-tests) and the Debug Console a [search](debugging.md#find-text) of their own.

| Setting | Effect |
| --- | --- |
| `workbench.list.defaultFindMode` | `highlight` keeps all rows. `filter` hides rows without a match. |
| `workbench.list.defaultFindMatchType` | `fuzzy` allows letters between the ones you type. `contiguous` does not. |

A button counts for its own tree until you close the window. **List: Toggle Find Mode** and **List: Toggle Find Match Type** can have keys of their own in **Preferences: Open Keyboard Shortcuts**, as `list.toggleFindMode` and `list.toggleFindMatchType`.

## Keep folders in view

When you scroll down in a tree, the folders around the first visible row stay at its top. This works in Explorer, Outline, Search, Testing, Problems, Comments, Source Control, Refactor Preview, the lists of breadcrumbs and the trees of extensions.

Click a folder at the top to go to its place in the tree. A click on the arrow in front of it closes it, too. With the keyboard, go to these rows with Tab. Then ↑ and ↓ choose one, Enter or Space goes to its place, and ← closes it.

| Setting | Effect |
| --- | --- |
| `workbench.tree.enableStickyScroll` | `false` turns this off. **View: Toggle Tree Sticky Scroll** changes the setting. |
| `workbench.tree.stickyScrollMaxItemCount` | The most rows that stay at the top. The default is 7. They never cover more than 40 % of the tree. |

## See what a folder contains

While the mouse is over a tree, thin lines show which rows belong to the same folder. A brighter line belongs to the folder that the selected row is in, or to the selected folder if it is open. This one also shows without the mouse.

| Setting | Effect |
| --- | --- |
| `workbench.tree.renderIndentGuides` | `onHover` is the default. `always` shows the lines without the mouse, too. `none` shows none. |
| `workbench.tree.indent` | How many pixels each step goes in, from 4 to 40. The default is 8. |

The settings apply to all trees, such as Explorer, Source Control, Testing, Test Results, Variables, Watch, the Debug Console and the trees of extensions. The lists of breakpoints and debug sessions and the files of a commit use the indent, but have no lines.

## Read long rows

Rows that are too long end with an ellipsis. Turn on `workbench.list.horizontalScrolling` to scroll to the side instead. Large trees get slower with it.

## Use the scroll bar

The scroll bar of a list shows while the mouse is over the list, and for a moment after it has scrolled. Drag its slider, or click beside the slider to go to that place. Turn on `workbench.list.scrollByPage` to go only one page up or down with such a click. If rows can scroll to the side, there is a second bar at the bottom that works the same way.

## Choose what a click does

| Setting | Values |
| --- | --- |
| `workbench.list.openMode` | `singleClick` opens the row you click. `doubleClick` only selects it and waits for a double click. |
| `workbench.tree.expandMode` | `singleClick` opens a folder with a click on its name. `doubleClick` waits for a double click. The arrow in front of the name always needs one click. |
| `workbench.list.multiSelectModifier` | `ctrlCmd` adds a row to the selection with Ctrl, or Cmd on macOS. `alt` does that with Alt. In Explorer and Search, the other key opens a file to the side. |

The lists in Source Control keep their own click behavior.

Click a file with the middle button to open it in a tab that stays. The keyboard is still in the list then. This works in Explorer, Search, Problems and the trees of extensions. In [Quick Open](quick-open.md#go-to-a-file) the list stays open, and in Source Control you see the file [among all changes of its group](changes.md).

Hold Alt (⌥ on macOS) while you click a folder to close it with all folders in it. The next click with Alt opens those again that you had opened before. This works in Explorer, Search, Outline, Source Control, Testing and the trees of extensions, but not if Alt selects several rows.
