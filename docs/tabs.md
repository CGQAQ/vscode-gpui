# Tabs and editor groups

Search the Command Palette for **View** to find every command on this page. [Arrange editors and the panel](layout.md) explains how to build a grid of groups. Shortcuts are for macOS. On Windows and Linux, use Ctrl in place of ⌘ unless noted.

## Close tabs

Right-click a tab, open **…** beside the tabs, or use a command. The menus only have the most common of these:

| Command | Shortcut |
| --- | --- |
| Close Editor | ⌘W, also Ctrl+F4 on Windows |
| Close Other Editors in Group | ⌥⌘T on macOS |
| Close Saved Editors in Group | ⌘K U |
| Close All Editors in Group | ⌘K W |
| Close All Editors | ⌘K ⌘W |
| Close All Editor Groups | ⌘K ⇧⌘W |

You can also close the tabs to the left or right, those in the other groups, or one file in every group.

One question covers every file with unsaved changes. **Save All** saves and closes them, and untitled documents ask where to go. **Cancel** closes nothing. A file that fails to save stays open.

These commands leave pinned tabs open, apart from **Close All Editor Groups** and **Close Editor Group**. ⌘W on a pinned tab moves to the last tab you used that isn't pinned. Set `workbench.editor.preventPinnedEditorClose` to `never` to close it instead, or use **Close Pinned Editor**.

Hold Alt and click the close button of a tab to close the others in its group.

Turn on `workbench.editor.closeOnFileDelete` to close a tab when another program deletes its file. Tabs with unsaved changes stay.

## Choose several tabs

Hold ⌘ and click tabs to choose several in one group, or hold Shift to choose all tabs up to the one you click. The tab that shows is always one of them. A second click with ⌘ takes a tab out. Click a tab, open another one or go to another group to end the choice.

These act on all chosen tabs, if you use them on one of them:

- the close button, the middle mouse button and ⌘W, which leaves pinned tabs open
- **Close Others**, which keeps the chosen ones
- **Keep Open**, **Pin**, **Unpin**, **Save**, **Copy Path** and **Copy Relative Path** in the menu
- **Reopen Editor With…**, which asks about one file after another and then opens all of them. If you close one of the lists, everything stays as it is.
- commands that split, copy or move an editor, also to another window
- dragging, for example to another group, an edge or out of the window

Choose two files and **Compare Selected** in their menu to see what is different. The one you right-click is on the left.

A tab that isn't chosen counts alone, and so do rows in **Open Editors**, which has its own selection. ⌘S and the shortcuts for paths only use the tab that shows.

## Switch tabs

| To open | macOS | Windows and Linux |
| --- | --- | --- |
| Tab 1 to 9 in the group | ⌃1 to ⌃9 | Alt+1 to Alt+9 |
| The last tab in the group | ⌃0 | Alt+0 |
| The next or previous tab in the group | ⌘K ⌥⌘→ or ⌘K ⌥⌘← | Ctrl+K Ctrl+PageDown or Ctrl+K Ctrl+PageUp |

**Open Next Editor** and **Open Previous Editor** continue in the next group. **Open Previous Recently Used Editor** goes further back each time you run it, without a list. Edit in a tab or open another one to start over.

Tab and Shift+Tab also stop at the active tab of each group. An editor uses Tab itself, so press Ctrl+M first, or ⌃⇧M on macOS. While a frame is around the tab, these keys work:

| Key | What it does |
| --- | --- |
| Left and Right, or Up and Down | Open the tab beside it, also from pinned tabs with a row of their own to the others |
| Home and End | Open the first or the last tab |
| Enter or Space | Go to the editor |
| Shift+F10, or the menu key | Open the menu of the tab |
| Tab | Go to the button that closes or unpins the tab |

The arrow keys keep the keyboard on the tabs, so that you can look through several files.

Hold Shift and turn the mouse wheel over the tab bar to switch tabs. With `workbench.editor.scrollToSwitchTabs` on, the wheel works without Shift.

## Where files open

A file opens in the active group. If another group already shows it, you get a second view with its own cursor. Set `workbench.editor.revealIfOpen` to `true` to go to the existing one.

**Enable Preview Editors** in the **…** menu beside the tabs decides whether a click in Explorer or Search opens a preview. The next preview replaces it.

**Go to Definition** keeps the tab you come from open, even if it was a preview. Set `workbench.editor.enablePreviewFromCodeNavigation` to `true` to let the next file replace it.

Settings, Keyboard Shortcuts and similar pages open [above the other editors](modal-editor.md).

### Lock a group

**Toggle Editor Group Lock** keeps other files out of a group, for example one that shows a terminal or a preview. Files then open in the unlocked group you used last, or in a new one. You can still drag a tab into a locked group. A padlock beside its tabs unlocks it.

You can also lock the only group. The next file then opens in a new group beside it. If you use [several windows](editor-windows.md), it opens in the window that you used last and that has room for it.

Groups that start with a terminal or a browser preview lock themselves. `workbench.editor.autoLockGroups` changes this per kind of editor:

```json
"workbench.editor.autoLockGroups": {
  "terminalEditor": false,
  "mainThreadWebview-markdown.preview": true
}
```

### Limit open tabs

Turn on `workbench.editor.limit.enabled` to close the tabs you used longest ago. `workbench.editor.limit.value` is how many stay, 10 by default. Pinned tabs, running terminals and files with unsaved changes never close this way. `workbench.editor.limit.excludeDirty` leaves changed files out of the count, and `workbench.editor.limit.perEditorGroup` counts each group separately.

### Use an empty group

**View: New Editor Group Right** and similar commands make an empty group. If there are several, those that you don't use are pale. High contrast themes also draw a line around the one with the keyboard. Tab and Shift+Tab go from one to the next. Right-click an empty group, or press Shift+F10, to open a file or a terminal there, to split it, to lock it or to close it.

## Split and join groups

Drag a tab or a file to an edge of an editor to split it. Drop it in the middle to use that group. Hold Alt, or Shift on macOS, to switch between splitting and not splitting while you drag. `workbench.editor.splitOnDragAndDrop` sets the default. Hold Shift while dropping a file to [insert it into the text](copying.md#drop-files-into-a-text) instead.

Files can also go between tabs, or behind the last one. If you drop several, the first one shows. To look at another tab before you drop something, wait above it for a moment.

### Move a whole group

Drag the empty end of a tab bar to move all of its tabs. If the bar shows one title only, drag that.

- In the middle of another group, the tabs join it. Between its tabs, they go there.
- At an edge of a group, your group goes to that side. The edges are wider than for a tab.
- Outside of the window, the group [gets a window of its own](editor-windows.md#move-or-copy-an-editor).

Hold Ctrl, or Option on macOS, to leave the group where it is and put copies there. With this key, you can also drop a group at an edge of itself.

**Split Editor into Left Group** and similar commands open the file in an existing group and create one if there is none. **Join Editor Group with Next Group** moves the tabs into the neighbor. **Remove Editor Group and Keep Its Editors** moves them to the group you used before.

Splitting three equal groups makes four equal ones, and closing one makes the others equal again. If you changed a width, only the group beside it changes. `workbench.editor.splitSizing` can always make all groups of a row equal with `distribute`, or always divide only one with `split`.

An editor or a whole group can also open [in another window](editor-windows.md). To choose the place, drag it out of the window. If you drop it on another window, it opens there. Hold Alt, or Option on macOS, while you drop to do nothing. With `workbench.editor.dragToOpenWindow` off it is the other way around. While no new window would open, you can drop the tab on another program to give it the file.

## Open a file where you left it

A file that you close and open again shows the same lines, with the same selection and folded parts. Each group remembers its own place in up to 100 files, also after a restart. When a group closes, its places are gone.

| Setting | What it changes |
| --- | --- |
| `workbench.editor.restoreViewState` | `false` opens files at the top. You can set it for one language. |
| `workbench.editor.sharedViewState` | `true` uses the place from another group if this one doesn't know the file. |
| `workbench.editor.restoreEditors` | `false` starts without the editors of the last session. Only those with unsaved changes come back. |

### Split an editor in its tab

**View: Split Editor in Group** shows a file twice in one tab, so that you can read one part while you change another. The keys are Ctrl+K Ctrl+Shift+\\, or Cmd+K Cmd+Shift+\\ on macOS. The same keys put the halves together again, and the part that you used last stays.

Both halves have the same text and the same undo steps. Each has its own cursor and folded lines, and scrolls by itself. Click a half to use it, or use **Focus First Side in Active Editor**, **Focus Second Side in Active Editor** and **Focus Other Side in Active Editor**.

Drag the line between the halves to resize them, and double-click it to make them equal. **Toggle Layout of Split Editor in Group** puts them one above the other, as does `vertical` in `workbench.editor.splitInGroupLayout`. The halves are still there after a restart.

Extensions see both halves and can mark text in each of them. For them, the half that you use is always the same editor: when you go to the other one, they hear that both cursors have moved.

## Name tabs

An untitled document takes its name from its first line, and **Save As** suggests it. Set `workbench.editor.untitled.labelFormat` to `name` to keep names like Untitled-1.

Files with the same name show their folders. `workbench.editor.labelFormat` can show the folder on every tab: `short` for its name, `medium` for the path in the workspace, or `long` for the full path.

Give files your own names with `workbench.editor.customLabels.patterns`:

```json
"workbench.editor.customLabels.patterns": {
  "**/static/**/*.html": "${filename} - ${dirname} (${extname})"
}
```

This shows `app/static/shop/index.html` as **index - shop (html)**. Patterns start with the workspace folder's name, or with `/` for a full path. `${dirname(1)}` is the folder above, and `${dirname(-1)}` the first folder of the path. If several patterns match, the most specific one wins.

## Buttons of extensions

Extensions can add buttons beside the tabs of files, notebooks, pictures, sounds, videos and PDFs. Those that run a file share one button. It has the command that you chose last in this folder, and the arrow beside it lists them all.

Some buttons do something else while you hold Alt (⌥ on macOS). The tooltip says what. Right-click a button to hide it.

## Change the tab bar

Right-click the empty part of the tab bar to show several tabs, one or none, and to move the buttons beside them to the title bar. The rest is in Settings:

| Setting | What it changes |
| --- | --- |
| `workbench.editor.tabSizing` | `fit` shows whole names, `shrink` lets tabs get narrower, and `fixed` gives them equal widths between `tabSizingFixedMinWidth` and `tabSizingFixedMaxWidth`. |
| `workbench.editor.wrapTabs` | Continues on another row instead of scrolling. |
| `workbench.editor.newTabButton` | Shows **+** after the last tab. It offers an untitled text file, a Markdown document and a page of the [browser](browser.md). What you picked last comes first. The button for new files at the right end of the bar goes away. |
| `workbench.editor.pinnedTabSizing` | Shows pinned tabs as icons with `compact`, or at one short width with `shrink`. |
| `workbench.editor.pinnedTabsOnSeparateRow` | Puts pinned tabs in a row of their own. |
| `window.density.editorTabHeight` | `compact` makes tabs lower. |
| `workbench.editor.showTabIndex` | Numbers the tabs. |
| `workbench.editor.showIcons` | Shows or hides file icons. |
| `workbench.editor.highlightModifiedTabs` | Draws a line above tabs with unsaved changes. |
| `workbench.editor.tabActionLocation` | Puts the close and unpin buttons on the left or right. |
| `workbench.editor.tabActionCloseVisibility` and `tabActionUnpinVisibility` | Show or hide those buttons. |
| `workbench.editor.tabActionReserveSpace` | With `false`, tabs that aren't active have no empty room for the close button. It appears on top of the name when you point at the tab. |
| `workbench.editor.titleScrollbarVisibility` | The thin scroll bar below tabs and breadcrumbs appears while you point at them. `visible` always shows it when something is out of view, and `hidden` never does. |
| `workbench.editor.titleScrollbarSizing` | `large` makes these scroll bars easier to grab. |
| `workbench.editor.decorations.badges` and `decorations.colors` | Show or hide the letters and the colors for changes, problems and marks of extensions. |
| `workbench.editor.alwaysShowEditorActions` | Shows the buttons beside the tabs of every group. Otherwise only the group with the keyboard has them, and the others have just **…**. |
| `workbench.editor.doubleClickTabToToggleEditorGroupSizes` | Double-clicking a tab enlarges its group with `expand`, fills the editor area with `maximize`, or does nothing with `off`. |

`workbench.editor.showTabs` and `workbench.editor.editorActionsLocation` are the settings behind the context menu.
