# Lists, questions, views and messages of extensions

Many extensions ask you to choose from a list, to type a name or to pick a file. Others have a view of their own or an entry in the status bar. They look and work as in VS Code.

## Choose from a list

- Type to filter. The start of a word, its capitals or a part of it are enough. Names that start with your text come first.
- Press Up and Down to go to another row, and Enter to choose it. Esc closes the list.
- Lists with boxes let you choose several rows. Down goes to the first row, Space changes its box, and Enter or **OK** takes all rows with a check. The number in the field counts them.
- The box in front of the field checks all rows, or none if all have a check. After you typed, it changes only the rows that you see.
- Rows can have icons, pictures or the icon of a file. Buttons of a row appear when you go there.
- Buttons of the whole list are in the title, in the field or behind it. The arrow at the left of the title goes one step back. Numbers such as `1/3` count the steps.

Some lists open before their rows are there. A line moves below the field while the extension looks for them.

## Type a text

The line below a field says what to type. Errors, warnings and hints take its place. Only an error keeps the field open when you press Enter.

## Choose files

Extensions use the dialog of your system. It has the kinds of files that the extension asks for, and starts in the right folder. You can also use [a list in the window](opening.md#choose-files-without-the-dialog-of-the-system).

Files of an extension, for example on a server, are not in the dialog of the system. A list in the window shows them:

- Type a path. The rows below show the folder, and the row that starts with your text becomes active.
- Press Enter to open a folder or choose a file. The row `..` goes up one folder.
- To save, type a name after the folder. If the file exists, a question follows.

## Read a message

A message moves to the list of notifications after a while. The extension waits until you close it there or choose one of its buttons.

## Use the views of extensions

- Stay on a row with the mouse to read more about it. The tooltip can have links and icons, and you can go into it with the mouse. **List: Show Hover** does the same for the row with the focus.
- Click a box, or press Space, to change it. The rows inside follow, and the row around them has a check once all of them have one. Some extensions decide this themselves.
- Drag rows to another place, or to the view of another extension that accepts them.
- Some views have a text above their rows, also with links and buttons.
- A line moves at the top of a view while its extension works. The icon of the view then shows a clock. For Source Control it is the same.

If an extension can't fill its view, a message says why, and the view is empty.

## Use the pages of extensions

Extensions can show pages of their own, in a tab or as a view. A view remembers what you did in its page, for example an open section, also after the next start. Each folder has its own memory for that.

A page can show files of the extension and of your folder, and files that only the extension can read. It can also talk to a server that the extension starts on this computer.

Right-click a page to cut, copy or paste. Extensions can add their own entries for what is under the mouse. Your [shortcuts work in a page](shortcuts.md#keys-in-pages) too, unless the page uses the key itself.

An extension can also show a file in an editor of its own. If it can do that, **Go to Symbol in Editor**, **Go to Line** and the breadcrumbs work there too.

### What pages store

Pages of the same kind share what they store, such as all pages of one editor of an extension. They find it again after a restart, and can send messages to each other. Pages of other extensions never see it. All of this is in `~/.code-gpui/pages`. Quit Code GPUI and delete this folder to start afresh.

It is not kept everywhere:

- On macOS 13 it lasts until you quit Code GPUI.
- On Linux it goes away with the last page of the app.

### Pages on Linux

On Linux, a browser on your computer draws the pages: Chromium, Google Chrome, Microsoft Edge, Brave, Vivaldi, or another one made of Chromium. Firefox can't do it. This also counts for [browser tabs](browser.md#on-linux), the Markdown preview, outputs of notebooks, PDF files, sound and videos.

The browser has no window. It also has a profile of its own, which goes away with the last page of an extension. So pages don't see your cookies and history, and your browser doesn't see the pages.

If there is no such browser, a page says so. Install one, and choose **Try Again** in the page. To use a certain browser, set `CODE_GPUI_BROWSER` to the path of its program before you start Code GPUI.

- Screen readers can't read these pages.
- The tools for developers don't open for them.
- We have only tried this with Microsoft Edge on Windows. If a page stays empty on your computer, [tell us](../CONTRIBUTING.md) which system and browser you have.

## Use the status bar

Entries of extensions have icons between their words, and tooltips with links. Some are there before their extension runs. A click starts it.

## Share a file

An extension can make a link to a file, or to the text that you selected in it. Turn on `workbench.experimental.share.enabled`, then click **Share…** beside the search field in the title bar, or press Ctrl+Alt+S, ⌥⌘S on macOS. The button and the key are only there while an extension can share something. A right click on the title bar offers to hide the button. You see the text before it goes to the clipboard, and you decide whether a link opens in the browser.

## Differences from VS Code

- On Linux, one dialog can't choose files and folders together. If an extension asks for both, you can choose folders.
- On macOS, pages of all extensions share the ports that they name. If two of them name the same one, both reach the server of the page that opened last.
