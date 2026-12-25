# Editors in other windows

Show files beside the main window, for example to compare two of them or to keep notes in view. Search the Command Palette for **New Window** to find most commands on this page.

## Move or copy an editor

Right-click a tab and choose one of these:

- **Move into New Window** takes the editor along with its unsaved changes, its cursor and its undo steps.
- **Copy into New Window** leaves the editor in place and shows the file a second time. The shortcut is Ctrl+K O, or ⌘K O on macOS.

Or drag a tab out of the window. A new window opens where you drop it, and a window that is there already takes the tab: into its tab bar, into a group, or at an edge as a group of its own. Hold Ctrl, or Option on macOS, to leave a copy behind.

Drag the empty end of the tab bar to do the same with all tabs of a group. You can also right-click it, or use **Move Editor Group into New Window** and **Copy Editor Group into New Window**.

**New Empty Editor Window** opens a window with an empty group.

Every view of a file shows the same text, so typing in one changes the others. Code lenses are only in the view that you used last, as in a split editor.

## Use the other window

Its editors work as in the main window: suggestions, parameter hints, hovers, quick fixes, renaming, Find, code lenses, comments and the marks beside changed lines. Tabs and groups work as well, with the usual commands, shortcuts and settings.

| To | Do this |
| --- | --- |
| Open another file there | Press Ctrl+P or ⌘P in that window. Definitions and links open there too. |
| Run a command | Open the Command Palette in that window. A command for a view, such as the Explorer or Source Control, shows it in the main window. |
| Go to the main window | Run **View: Switch to Main Window** in the Command Palette of that window. |
| Take one editor back | Drag its tab to the main window, or right-click it and choose **Return Editor to Main Window**. |
| Take everything back | Run **Restore Editors into Main Window**. |

A file that you choose in a view of the main window opens in the main window.

Click the padlock at the right end of the tabs to [keep other files out](tabs.md#lock-a-group) of a group, for example the one with your notes. This also works if the window has only one. Files that you open there go to another window then. Click the padlock again to let them in.

When you close a window, its files close too. Files with unsaved changes and terminals that still run something go to the main window instead.

### Title bar and status bar

The title bar has the field for Quick Open, the two buttons to go back and forward, and the buttons of the window. The settings of the main window, such as `window.title`, `window.commandCenter` and `window.titleBarStyle`, also work here. With the title bar of the system, the buttons for compact mode and to stay on top are at the right end of the tabs.

The status bar tells about the active editor of that window: the position, the indentation, the encoding, the end of lines and the language. Click an item to change it. Everything about the project, such as the branch, stays in the main window. Press F6 to go to the status bar and back with the keyboard, and turn it off for all windows with `workbench.statusBar.visible`.

### Compact mode

Click the button with four corners in the title bar to hide the tabs and the status bar and leave more room for the text. Click it again to bring them back. A second tab in that window brings them back, too. **Toggle Window Compact Mode** does the same for the window you used last.

### Keep it on top

On Windows, click the pin in the title bar to keep the window above all others, for example while you type in another app. Click it again to stop.

## After a restart

The windows come back with their groups, tabs, unsaved changes, size and position, and stay on top if they did before. If their display is missing, they move to a visible one. An empty window doesn't come back.

## Everything but text files

Comparisons, merges, notebooks, search editors, pictures, media, PDF files, web pages, the settings and the other pages of Code GPUI, pages of extensions and [terminals](terminal.md#give-a-terminal-its-own-window) can be in any window, too.

They take along what is in them: the form that you filled in on a page, the place where you read, a song that plays, the outputs of a notebook.

Text files, notebooks, pictures, media files and most custom editors of extensions can be copied. Everything else exists only once, so copying moves it. The button for the full screen in the player of a video lets it fill the window, until you use it again or press <kbd>Escape</kbd>.

## Differences from VS Code

- What a language extension tells in the status bar, for example that it still starts, is only in the window you use.
