# Editors in other windows

Show files beside the main window, for example to compare two of them or to keep notes in view. Search the Command Palette for **New Window** to find most commands on this page.

## Move or copy an editor

Right-click a tab and choose one of these:

- **Move into New Window** takes the editor along with its unsaved changes, its cursor and its undo steps.
- **Copy into New Window** leaves the editor in place and shows the file a second time. The shortcut is Ctrl+K O, or ⌘K O on macOS.

Or drag a tab out of the window. A new window opens where you drop it, and a window that is there already takes the tab: into its tab bar, into a group, or at an edge as a group of its own. Hold Ctrl, or Option on macOS, to leave a copy behind.

Right-click the empty part of the tab bar, or use **Move Editor Group into New Window** and **Copy Editor Group into New Window**, to do the same with all tabs of a group.

**New Empty Editor Window** opens a window with an empty group.

Every view of a file shows the same text, so typing in one changes the others. Code lenses are only in the view that you used last, as in a split editor.

## Use the other window

Its editors work as in the main window: suggestions, parameter hints, hovers, quick fixes, renaming, Find, code lenses, comments and the marks beside changed lines. Tabs and groups work as well, with the usual commands, shortcuts and settings.

| To | Do this |
| --- | --- |
| Open another file there | Press Ctrl+P or ⌘P in that window. Definitions and links open there too. |
| Run a command | Open the Command Palette in that window. A command for a view, such as the Explorer or Source Control, shows it in the main window. |
| Take one editor back | Drag its tab to the main window, or right-click it and choose **Return Editor to Main Window**. |
| Take everything back | Run **Restore Editors into Main Window**. |

A file that you choose in a view of the main window opens in the main window.

If the window has several groups, click the padlock at the right end of the tabs to [keep other files out](tabs.md#lock-a-group) of one, for example the one with your notes. Click it again to let them in.

When you close a window, its files close too. Files with unsaved changes and terminals that still run something go to the main window instead.

### Compact mode

Click the button with four corners at the right end of the tabs to hide them and leave more room for the text. A pale button in the corner of the editor brings them back. So does a second tab in that window. **Toggle Window Compact Mode** does the same for the window you used last.

### Keep it on top

On Windows, click the pin at the right end of the tabs to keep the window above all others, for example while you type in another app. Click it again to stop.

## After a restart

The windows come back with their groups, tabs, unsaved changes, size and position, and stay on top if they did before. If their display is missing, they move to a visible one. An empty window doesn't come back.

## Pictures, media, settings and terminals

Pictures, sounds, videos, PDF files, comparisons of pictures, the settings, keyboard shortcuts, profiles, pages about extensions, tools for developers and [terminals](terminal.md#give-a-terminal-its-own-window) can be in any window, too.

Pictures and media files can also be copied, with their zoom. There is only one page of each other kind, so copying moves it. Sounds, videos and PDF files are read again in the new window and begin at the start. The button that shows a video large only works in the main window.

## Differences from VS Code

- Notebooks, comparisons of texts, merges and editors of extensions stay in the main window.
- Compact mode hides the tabs, but not the title bar of the system.
- Windows have no status bar of their own.
