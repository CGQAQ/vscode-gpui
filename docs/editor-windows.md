# Editors in other windows

Show files beside the main window, for example to compare two of them or to keep notes in view. Search the Command Palette for **New Window** to find most commands on this page.

## Move or copy an editor

Right-click the tab of a text file and choose one of these:

- **Move into New Window** takes the editor out of the main window. Its tab stays there with two buttons. **Focus Window** goes to the other window, and **Return Editor Here** brings the editor back.
- **Copy into New Window** leaves the editor in place and shows the file a second time. The shortcut is Ctrl+K O, or ⌘K O on macOS.

Or drag a tab out of the window. A new window opens where you drop it, and a window that is there already takes the editor. Hold Ctrl, or Option on macOS, to leave a copy behind.

Right-click the empty part of the tab bar, or use **Move Editor Group into New Window** and **Copy Editor Group into New Window**, to do the same with all text files of a group. Other editors stay, and a message tells how many.

Untitled documents and files with unsaved changes can move too. Every window shows the same text, so typing in one changes the others. Each one keeps its own cursor and undo steps.

## Use the other window

| To | Do this |
| --- | --- |
| Switch between its files | Click a tab, or use the shortcuts for the next and previous editor. |
| Save | Click **Save**, or press Ctrl+S or ⌘S. |
| Show another file there | Click **+** and choose a file from the main window, **Open File…** or **New File**. |
| Take one editor back | Click **Return to Main Window**, or close its tab. A copy just closes. |
| Take everything back | Run **Restore Editors into Main Window**, or close the window. |

**New Empty Editor Window** opens a window with only that list of files.

### Ask about the text

The text in another window has the colors, inlay hints, folds and problems of the main window, and marks beside changed lines. Each window folds its own lines.

| To | Do this |
| --- | --- |
| See what a name is or what is wrong | Move the mouse over it, or run **Show or Focus Hover** with its shortcut. |
| Go to the definition | Press F12, or hold Ctrl or ⌘ and click the name. |
| List the references | Press Shift+F12. |
| Open a link | Hold Ctrl or ⌘ and click it. |

A definition in the same file stays in the window. Other files, links and lists of several places open in the main window.

### Compact mode

Click the button with four corners at the right end of the tabs to hide them and leave more room for the text. A pale button in the corner of the editor brings them back. So does a second file in that window. **Toggle Window Compact Mode** does the same for the window you used last.

### Keep it on top

On Windows, click the pin at the right end of the tabs to keep the window above all others, for example while you type in another app. Click it again to stop.

## After a restart

Windows with moved editors come back with their files, size and position, and stay on top if they did before. If their display is missing, they move to a visible one. Copies and empty windows don't come back. A file that conflicts with recovered text stays in the main window.

If the text changes in two windows at the same moment, the changes of the other window go into an untitled document, so nothing is lost.

## Pictures, media, settings and terminals

Pictures, sounds, videos, PDF files, comparisons of pictures, the settings, keyboard shortcuts, profiles, pages about extensions, tools for developers and [terminals](terminal.md#give-a-terminal-its-own-window) use the same commands, but their windows work like a part of the main window:

- Nothing stays behind when you move a tab. Closing it there closes it.
- Drag tabs from any window to any other one. At an edge a tab gets a group of its own.
- Split, join and switch groups with the usual commands and shortcuts.
- Quick Open and the Command Palette open in the window that you type in. A picture or media file that you choose there opens in it, a text file in the main window.

Pictures and media files can also be copied, with their zoom. There is only one page of each other kind, so copying moves it. Sounds, videos and PDF files are read again in the new window and begin at the start. The button that shows a video large only works in the main window.

These windows come back after a restart with their pictures, media files and terminals. Text files can't go to them yet.

## Differences from VS Code

- Notebooks, comparisons of texts and editors of extensions can't open in another window.
- A moved text file keeps a tab in the main window. Closing it in the other window returns it instead of closing the file.
- Closing a file in the main window also closes its copies.
- Windows with text files have no suggestions, quick fixes, code lenses, color boxes, comments or test coverage. A click on a changed line doesn't compare it.
- Commands in hovers don't run there. Links to web pages work.
- Windows with text files have no groups, no Quick Open and no Command Palette.
- Compact mode hides the tabs, but not the title bar of the system.
- Close the other windows before you add or remove workspace folders.
