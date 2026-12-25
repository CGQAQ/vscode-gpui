# Problems in your code

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. The settings below are also in Settings. Search for **Problems** there.

Press **Ctrl+Shift+M** to open Problems and press it again to close them. The status bar counts errors, warnings and infos. Click the numbers to do the same with the mouse. Hints are not in the list. The editor marks them with dots or faded text. New files that you have not saved are in the list too.

## Read the list

The list starts as a tree of files. Each file shows its folder and the number of its problems. Problems with more lines or with related places in other files show them below. Click a related place to go there. A button at the end of a long message hides all but its first line. **Problems: Show message in single line** does this for all messages.

Click **View as Table** for one row per problem. Click a column to sort by it, click it again to turn the order around, and a third time for the usual order. A window remembers what you choose. `problems.defaultViewMode` decides how a new workspace starts.

To set the width of a column, give `list.resizeColumn` a key in **Preferences: Open Keyboard Shortcuts** and press it in the table. Choose the column and type its part of the table in percent. The window remembers the widths.

A click opens a problem in a preview tab and leaves the keyboard in the list. A double-click keeps the tab open and goes to the editor. An underlined code opens a web page about the problem, after a [question](links.md) if you don't trust the site.

| Key in the list | Action |
| --- | --- |
| ↑ ↓ ← → | Move, close and open rows |
| Enter | Go to the problem |
| Ctrl+Enter | Open it to the side |
| Ctrl+. | Choose a quick fix |
| Ctrl+C | Copy the chosen problems |
| Ctrl+A | Choose all problems |
| Ctrl+F, or a letter | Go to the filter |
| Escape | Back to the editor |

Hold **Shift** or **Ctrl** while you click to choose several rows.

When you change to another file, the list scrolls to its problems. Set `problems.autoReveal` to `false` to stop that.

## Filter the list

Type a part of a message, or some letters of a file name, a source or a code. The letters can have others between them, so `utl` finds `util.ts`. Put `!` first to hide what the text finds:

- `unused import` shows the problems whose message has these words.
- `!unused` shows all others.

Names of files and folders can have wildcards, and commas between them. `!` before a name leaves it out:

- `*.ts, *.tsx, !**/generated/**` shows TypeScript files outside generated folders.
- `Cargo.toml` or `src/parser` shows one file or all files of a folder. Upper and lower case count here.
- `./src/**` starts at the folder of the workspace.
- `@source:rustc` shows the problems of one tool. Use quotes for a name with spaces.
- `!@source:"Example Checker"` hides one.

The buttons beside the field hide errors, warnings or infos, show only the active file, and hide files from `files.exclude`. While something is hidden, the view says how many problems it shows. **Clear All Filters** brings everything back. The status bar and the marks in editors do not change.

Press **Ctrl+↓** to go from the filter to the list and **Ctrl+↑** to come back. **↑** and **↓** bring back earlier filters, and **↓** also goes to the list after the newest one. A window remembers its filter.

## See which files have problems

A file with errors or warnings has their color in Explorer, in Open Editors, on its tab and in the results of a search. The number beside the name counts them, also in Source Control. A folder with such a file has the color too, and a dot. If a file is also changed, its letter comes after the number.

Set `problems.decorations.enabled` to `false` to hide all this. The settings `explorer.decorations.colors` and `explorer.decorations.badges` hide only one of them in Explorer, and there are the same two for [tabs](tabs.md).

## Go from problem to problem

**F8** goes to the next problem after the cursor and shows its message. After the last one in a file it goes on in the next file. **Alt+F8** stays in the file. Add **Shift** to go back. **Escape** closes the message.

In each file **F8** starts with errors, then come warnings and infos. Set `problems.sortOrder` to `position` to go from top to bottom.

Set `problems.showCurrentInStatus` to `true` to see the problem at the cursor in the status bar.

## Fix or copy a problem

Choose a problem and click the light bulb or press **Ctrl+.** to see its fixes. If you have changed the text since the problem was reported, wait for the new report first.

Right-click a problem for its fixes or to copy it. **Copy** takes all details as JSON and **Copy Message** only the text. On a file **Copy** takes all of its problems, and on a related place **Copy Message** takes its text.

## Settings

| Setting | Default | Effect |
| --- | --- | --- |
| `problems.defaultViewMode` | `tree` | `table` shows one row per problem until you choose something else |
| `problems.autoReveal` | `true` | Scroll to the file that you open |
| `problems.sortOrder` | `severity` | `position` makes F8 go from top to bottom |
| `problems.showCurrentInStatus` | `false` | Show the problem at the cursor in the status bar |
| `problems.decorations.enabled` | `true` | Show the colors and numbers of problems on [files and folders](#see-which-files-have-problems) |
| `problems.visibility` | `true` | `false` removes the lines under problems, their marks on files and in the [Outline](explorer.md), and shows a reminder in the status bar |
