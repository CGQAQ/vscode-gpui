# Files in Explorer

Shortcuts are for Windows unless noted. The settings below are also in Settings. Search for **Explorer** there.

## Arrange files

A folder that contains only one other folder shares its row, for example `java\com\acme`. Click a part of the row to choose that folder, or use the left and right arrow keys. Set `explorer.compactFolders` to `false` to give every folder its own row.

Changed files have a color and a letter from source control, and extensions can add their own. A folder with such files has the color of the first one, and a dot. Names that Git ignores are gray. Rest the mouse on a name to see what the marks mean.

You see the same marks in Open Editors, breadcrumbs and views of extensions, on [tabs](tabs.md), in the results of a [search](search.md) and in Source Control. Set `explorer.decorations.colors` or `explorer.decorations.badges` to `false` to hide either in the Explorer and in these views. Tabs and Search have settings of their own.

`explorer.sortOrder` decides what comes first:

| Value | Order |
| --- | --- |
| `default` | Folders, then files, by name |
| `mixed` | Files and folders together, by name |
| `filesFirst` | Files, then folders, by name |
| `type` | Folders by name, then files by extension |
| `modified` | Folders, then files, latest change first |
| `foldersNestsFiles` | Folders, then files with nested files, then other files |

Use `explorer.sortOrderLexicographicOptions` to put upper case (`upper`) or lower case (`lower`) names first, or to follow the Unicode order (`unicode`). `explorer.sortOrderReverse` turns the order around.

### Nest related files

Set `explorer.fileNesting.enabled` to `true` to show related files under one file, such as `app.js` under `app.ts`. Add your own patterns next to the built-in ones:

```json
{
  "explorer.fileNesting.enabled": true,
  "explorer.fileNesting.patterns": {
    "*.vue": "${capture}.css, ${capture}.test.ts"
  }
}
```

`${capture}` stands for the text that `*` matches. Set `explorer.fileNesting.expand` to `false` to start with closed nests. While a nest is closed, deleting, cutting or copying its first file includes the files under it.

## Find a file in the tree

Explorer selects the file you are editing. Set `explorer.autoReveal` to `false` to stop that, or to `focusNoScroll` to select the file without scrolling. Files that match `explorer.autoRevealExclude` stay unselected. **File: Reveal Active File in Explorer View** selects one anyway.

With the keyboard in the tree, type the first letters of a name to go to it. Set `workbench.list.typeNavigationMode` to `trigger` to do that only after **List: Trigger Type Navigation**.

### Search for a name

Press **F3** or **Ctrl+Alt+F** in the tree and type part of a file or folder name. [Other trees](lists.md#find-a-name-in-a-tree) have the same field. A search covers closed folders too. The number next to a closed folder counts the matches inside.

| Key | Action |
| --- | --- |
| Enter or ↓ | Go to the matches in the tree |
| ↑ and ↓ in the tree | Go to the previous or next match |
| Escape | Close the search and show all files |

The first button next to the field hides everything that does not match. The second one also finds names that contain the letters with others between them, such as `rme` in `readme.txt`. Set `workbench.list.defaultFindMode` to `filter` or `workbench.list.defaultFindMatchType` to `contiguous` to start the other way. Each root shows up to 512 matches. Files that Explorer hides are left out.

This also works in a [folder on another computer](remote.md#search) and in a [virtual folder](virtual-folders.md#search).

Files that other programs add, rename or remove show up within about a second. Folders you opened are open again when you return to a workspace.

## Show other views

Explorer can show three more views around the files. Click the header of a view to open or close it, and drag the line above a header to change its size. [Views of extensions](window.md#use-the-views-of-extensions) follow below them. Choose which views to show in the **…** menu of the Explorer header. A workspace remembers sizes and closed views, and your profile remembers which views you hid.

You can drag the header of each of these views to [another place](window.md#move-views-to-another-place), for example Outline to the secondary side bar.

The buttons in a header appear while you point at the view or use it with the keyboard. Set `workbench.view.alwaysShowHeaderActions` to `true` to keep them.

### Open Editors

**Open Editors** lists the editors of all groups above the files. It is hidden at first. Show it from the **…** menu, or press Ctrl+K E (⌘K E on macOS) to go to it.

- Click a row to go to that editor, or double-click it to keep a preview open. Middle-click closes it.
- Move over a group to save or close all of its editors.
- Hold Ctrl (⌘ on macOS) and click to choose several editors, or Shift for all in between. Shift+Up and Shift+Down do the same, and Ctrl+A chooses all. Save, **Revert File**, **Copy Path** and Close then work on all of them, also from the menu. With two files, the menu compares them.
- Hold Alt and click to open an editor to the side.
- Drag rows to move editors within a group or to another one.
- The number in the header counts the unsaved editors. Click it to go to the next one.

`explorer.openEditors.visible` sets how many rows show before the list scrolls, and `explorer.openEditors.minVisible` how many it keeps with fewer editors. Set `explorer.openEditors.sortOrder` to `alphabetical` or `fullPath` for another order.

### Outline

**Outline** lists the symbols of the active editor. A language extension has to provide them. Click a symbol to go to it, double-click to select all of it, or hold Ctrl (⌘ on macOS) to open it to the side. If several extensions provide symbols, each has a row with its name around them. In a [comparison](comparisons.md), Outline lists the symbols of the modified side and goes to them there.

Drag a symbol to an editor or to the edge of one to open its file there, with the symbol selected. Hold Shift to drop the path of the file into the text instead.

| Key | Action |
| --- | --- |
| Enter | Go to the symbol and into the editor |
| Ctrl+Enter | Open to the side |
| ← and → | Close or open a symbol |
| F3 or Ctrl+Alt+F | Find a symbol |
| Letters | Go to a symbol by name |

The buttons in the header collapse or expand everything. The **…** menu turns on **Follow Cursor** and sorts by position, name or category. While you search, **Filter on Type** hides everything that does not match.

Names of symbols with errors or warnings are colored and show their number. Set `outline.problems.colors` or `outline.problems.badges` to `false` to stop that, or `outline.problems.enabled` for both. Hide kinds of symbols with settings such as `outline.showVariables`, also for one language:

```json
{
  "[javascript]": { "outline.showVariables": false }
}
```

Set `outline.collapseItems` to `alwaysCollapse` to start with closed symbols. `outline.icons` hides the icons.

### Timeline

**Timeline** shows [the history of the active file](timeline.md).

## Create and rename

Enter a path such as `parts/button.css` to create the folders along with the file. The field warns you about a name that is taken or not allowed.

Press **F2** to rename. The name without its extension is selected. Press F2 again to select everything, and once more to select the extension. Clicking elsewhere keeps a valid new name. Press Escape to keep the old one.

## Delete

| Command | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Move to the Recycle Bin or Trash | Delete | ⌘⌫ | Delete |
| Delete permanently | Shift+Delete | ⌥⌘⌫ | Shift+Delete |

Deleting permanently skips the Recycle Bin and always asks first. If a file cannot go to the Recycle Bin, Code GPUI offers to delete it permanently instead. Files with unsaved changes get a separate question.

Set `explorer.confirmDelete` to `false` to skip the question for the Recycle Bin. With `files.enableTrash` set to `false`, Delete is permanent.

Extensions can move and delete files too. Code GPUI asks only if something would be lost: for files with unsaved changes, and for files that would not go to the Recycle Bin.

## Undo changes to files

Press **Ctrl+Z** in Explorer to take back the last file you created, renamed, moved, copied or deleted. Press **Ctrl+Y** or **Ctrl+Shift+Z** to do it again. On macOS, use ⌘Z and ⇧⌘Z. The menu commands **Undo** and **Redo** do the same while Explorer has the keyboard.

- A deleted item returns with its contents, even after you deleted it permanently. Code GPUI keeps up to 5 MB per file and 50 MB per deletion in memory. If something was larger, look in the Recycle Bin.
- If another file has taken the name of a deleted one, move that file away and undo again.
- Undoing a move or copy does not bring back a file it replaced. That file is in the Recycle Bin.
- If an extension changed texts along with the file, such as the imports of a renamed module, they go back with it. **Ctrl+Z** in such a text asks whether to take back both.
- What an extension moves or deletes can be undone in the same way. If the same edit changed texts or notebooks, one Undo takes back all of it, in Explorer or in one of those files.
- Closing the window or opening another folder in it forgets these steps.

Code GPUI asks before it removes a file you created or copied. Set `explorer.confirmUndo` to `light` to ask only about created files, or to `verbose` to ask every time. Set `explorer.enableUndo` to `false` to turn off undo in Explorer.

## Copy, move and drop

Copies start right away and get a free name, such as `notes copy.txt`. Set `explorer.incrementalNaming` to `smart` to count up a number in the name, or to `disabled` to replace the existing file after a review.

Pasting cut files moves them. You review the names only if one is taken. Moving files by dragging asks first unless you choose **Move and Don’t Ask Again** or set `explorer.confirmDragAndDrop` to `false`. Turn dragging off with `explorer.enableDragAndDrop`.

You can also paste copied files into another window of Code GPUI, or [into a text](copying.md#paste-files-into-a-text) to insert their paths. Files that you cut in one window are copied by the others. Pasting files of another computer needs a window with a folder of that computer.

You can paste files copied in another program, or drop them on a folder. A closed folder opens if you wait above it, and the list [scrolls near its ends](lists.md#drag-rows). Drop a folder on a workspace root to copy it or add it to the workspace. Existing files are replaced only after a review. A single dropped file opens unless `explorer.autoOpenDroppedFile` is `false`. `explorer.confirmPasteNative` controls the question before a paste.

You can copy and move up to 10,000 files and folders at a time, with all that is in them. Unsaved text goes along when a file moves, but a copy has what is saved. Links, and the folders and the file of the workspace itself, stay where they are.

A move to another disk copies the files first. The originals are deleted when all copies are there. Meanwhile, a row above the files says **Moving files…**. **Cancel** or Escape stops it, and everything stays as it was. An editor of an extension for files that are not text has to be saved before.

### Open editors of a file with a new name

Tabs follow their file when you rename or move it or one of its folders. This is also true for pictures, sounds, PDF files and editors of extensions, with what is not saved in them. A page of an extension starts anew.

If the new name belongs to another editor, that one opens in the tab. For example, a picture `plan.svg` becomes a text when you name it `plan.txt`. Unsaved text stays in the text editor.

Comparisons with the file close, because one of their sides is gone. Unsaved text in them gets a tab of its own.

You can copy and move up to 128 files and folders at a time, with 10,000 entries, 128 levels and 1 GiB in them. Moving works only on the same disk. Unsaved text goes along when a file moves, but a copy has what is saved. Links, and the folders and the file of the workspace itself, stay where they are.

Files that are open in an editor of an extension, as a picture or as a PDF can't be renamed or moved. Close them first.

An extension can propose changes for a new name, for example in imports. **Inspect Proposed Edits…** shows them. You can take them, go on without them or cancel.

## Changes by other programs

Explorer and extensions notice when other programs change something in the workspace. Large folders with build results can slow this down. Leave them out with `files.watcherExclude`, which takes paths and patterns:

```json
"files.watcherExclude": { "out": true, "**/target/**": true }
```

Files that are open in an editor are still checked. Folders that are links to another place are not watched for extensions. Add them to the list `files.watcherInclude` to change that.

## Commands for a file

Right-click a file, a folder or a tab, or use these shortcuts. Outside of Explorer they apply to the active editor’s file.

| Command | Windows | macOS and Linux |
| --- | --- | --- |
| Copy Path | Shift+Alt+C | ⌥⌘C or Ctrl+Alt+C in Explorer |
| Copy Relative Path | Ctrl+K Ctrl+Shift+C | ⌥⇧⌘C or Ctrl+Shift+Alt+C in Explorer |
| Copy Path of Active File | Ctrl+K P | ⌘K P or Ctrl+K P |
| Reveal in File Explorer or Finder, or Open Containing Folder | Shift+Alt+R | ⌥⌘R or Ctrl+Alt+R in Explorer |
| The same for the active file | Ctrl+K R | ⌘K R or Ctrl+K R |
| Find in Folder | Shift+Alt+F in Explorer | ⌥⇧F or Shift+Alt+F in Explorer |
| Open New External Terminal | Ctrl+Shift+C | ⇧⌘C or Ctrl+Shift+C |

- **File: Open Active Editor in New Empty Workspace** opens the file in a window without a folder. To keep this workspace, [open it in an editor window](editor-windows.md) instead.
- **Open in Images Preview** shows [all images of a folder](images.md#all-images-of-a-folder).
- **Select for Compare**, then **Compare with Selected** on another file opens a comparison. With two files selected, choose **Compare Selected**. **File: Compare Active File With…** asks for the other file. Documents without a file have these commands in their menu under **Open Editors**.
- **Open in Integrated Terminal** starts a terminal in the folder. Set `terminal.explorerKind` to `external` or `both` to offer the system’s terminal, which opens once for each selected folder. Name another program with `terminal.external.windowsExec`, such as `wt.exe`, with `terminal.external.osxExec` or `terminal.external.linuxExec`.
- `explorer.copyPathSeparator` and `explorer.copyRelativePathSeparator` choose between `/` and `\` in copied paths.

Commands that extensions add stand in the same groups and order as in VS Code. Extensions can also call these commands with a file of their own.
