# Arrange editors and the panel

The [guide to tabs and groups](tabs.md) explains tabs, and the [guide to the window](window.md#arrange-the-window) the side bars. This page is about the place of groups, and about views with less around the text.

## Split an editor

Press Ctrl+\\ (⌘\\ on macOS) to split an editor. Both sides show the same text with the same steps of Undo. Each has its own cursor, folded lines and scroll position. Untitled files can be split too.

To open a file beside the active one, right-click it in Explorer and choose **Open to the Side**. **View: Split Editor Orthogonal** splits in the other direction.

## Build a grid

**View → Editor Layout** has ready layouts: one to three columns, two or three rows, four groups in a grid, and mixtures. It keeps your groups in their order. New places stay empty until you open something there. If there are fewer places than groups, the last place takes the rest.

| To do this | Windows and Linux | macOS |
| --- | --- | --- |
| Go to group 1 to 8 | Ctrl+1 to Ctrl+8 | ⌘1 to ⌘8 |
| Go to the last tab of the group | Ctrl+9 | ⌘9 |
| Go to the group on this side | Ctrl+K Ctrl+arrow | ⌘K ⌘arrow |
| Move the whole group | Ctrl+K arrow | ⌘K arrow |
| Swap rows and columns | Shift+Alt+0 | ⌥⌘0 |
| Move the tab within the group | Ctrl+Shift+Page Up, Page Down | ⌘K ⌘⇧← , ⌘K ⌘⇧→ |
| Move the tab to the group before or after | Ctrl+Alt+←, Ctrl+Alt+→ | ⌃⌘←, ⌃⌘→ |
| Move the tab to the first or last group | Shift+Alt+1, Shift+Alt+9 | ⌃⌘1, ⌃⌘9 |

At the edge of the window, going to another group starts at the other side. The commands with **Without Wrap** stop there. A tab that you move to a side without a group makes a new one.

**View: New Editor Group** makes an empty group on a side. **View: Duplicate Editor Group** copies the files of a group with their order and pins. Close an empty group with its **×** or Ctrl+W (⌘W).

With the mouse, drag a tab between other tabs, into another group, or to the edge of an editor for a new group. Hold Ctrl (⌥ on macOS) while you drop to copy the tab.

## Change the sizes

Drag the line between two groups. A double click makes both equal.

| Command | Windows and Linux | macOS |
| --- | --- | --- |
| **Toggle Maximize Editor Group** shows only this group, or all again | Ctrl+K Ctrl+M | ⌘K ⌘M |
| **Reset Editor Group Sizes** makes all equal | Ctrl+K = | ⌘K = |
| **Expand Editor Group** gives it most of the room | | |
| **Increase Current View Size**, **Decrease Current View Size** change the editor, side bar or panel with the keyboard | | |

Going to another group also ends a maximized one.

## Settings for groups

| Setting | What it does |
| --- | --- |
| `workbench.editor.closeEmptyGroups` | `false` keeps a group when its last tab closes |
| `workbench.editor.openSideBySideDirection` | `down` opens files below instead of at the right |
| `workbench.editor.openPositioning` | Where a new tab goes: `right` of the active one, `left`, `first` or `last` |
| `workbench.editor.focusRecentEditorAfterClose` | `false` goes to the tab at the right after you close one, not to the one that you used before |

## Zen Mode

**View → Appearance → Zen Mode**, or Ctrl+K Z (⌘K Z on macOS), hides everything but the editor. The editor is in the middle of a full screen, without line numbers. Notifications wait behind the bell, but errors and questions still appear. The same keys end it, and so does Escape twice in the text. The window then looks as it did before.

Search the settings for **Zen Mode** to keep line numbers, tabs or the window as they are. `zenMode.restore` decides whether a window that closed in Zen Mode starts in it.

## Centered Layout

**View → Appearance → Centered Layout** puts margins beside the editor. Drag an edge to change both of them, or hold Alt (⌥ on macOS) for one. A double click brings back the usual size.

`workbench.editor.centeredLayoutFixedWidth` keeps the width of the text when the window changes. It starts with 900 pixels. `workbench.editor.centeredLayoutAutoResize` takes the margins away while there are several groups or a comparison.

## Move the panel

**View: Move Panel** puts the panel with Problems, Output, Debug Console and Terminal at the bottom, the top, the left or the right. The **…** menu of the panel does the same. Terminals and programs go on.

Each workspace remembers the place and the size. `workbench.panel.defaultLocation` is the place for new ones, and **View: Reset Panel Position and Size** goes back to it. The [guide to the window](window.md#panel) explains the width of the panel and how to maximize it.
