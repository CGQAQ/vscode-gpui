# Lists, questions and messages of extensions

Many extensions ask you to choose from a list, to type a name or to pick a file. They look and work as in VS Code.

## Choose from a list

- Type to filter. The start of a word, its capitals or a part of it are enough. Names that start with your text come first.
- Press Up and Down to go to another row, and Enter to choose it. Esc closes the list.
- Lists with boxes let you choose several rows. Down goes to the first row, Space changes its box, and Enter takes all rows with a check.
- Rows can have icons, pictures or the icon of a file. Buttons of a row appear when you go there.
- Buttons of the whole list are in the title, in the field or behind it. The arrow at the left of the title goes one step back. Numbers such as `1/3` count the steps.

Some lists open before their rows are there. A line moves below the field while the extension looks for them.

## Type a text

The line below a field says what to type. Errors, warnings and hints take its place. Only an error keeps the field open when you press Enter.

## Choose files

Extensions use the dialog of your system. On Windows, it has the title and the kinds of files that the extension asks for, and starts in the right folder. You can also use [a list in the window](opening.md#choose-files-without-the-dialog-of-the-system).

Files of an extension, for example on a server, are not in the dialog of the system. A list in the window shows them:

- Type a path. The rows below show the folder, and the row that starts with your text becomes active.
- Press Enter to open a folder or choose a file. The row `..` goes up one folder.
- To save, type a name after the folder. If the file exists, a question follows.

## Read a message

A message moves to the list of notifications after a while. The extension waits until you close it there or choose one of its buttons.

## Differences from VS Code

- Lists with several choices have a line with the number of chosen rows and **OK** at the bottom. VS Code shows them beside the field, with a box that checks all rows.
- On macOS and Linux, the dialog of the system shows neither the title nor the kinds of files.
- In the list for files of an extension, the rest of a name isn't added while you type.
