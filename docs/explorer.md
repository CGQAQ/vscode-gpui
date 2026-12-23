# Files in Explorer

Shortcuts are for Windows unless noted. The settings below are also in Settings. Search for **Explorer** there.

## Arrange files

A folder that contains only one other folder shares its row, for example `java\com\acme`. Click a part of the row to choose that folder, or use the left and right arrow keys. Set `explorer.compactFolders` to `false` to give every folder its own row.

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

With the keyboard in the tree, type the first letters of a name to go to it.

Files that other programs add, rename or remove show up within about a second. Folders you opened are open again when you return to a workspace.

## Create and rename

Enter a path such as `parts/button.css` to create the folders along with the file. The field warns you about a name that is taken or not allowed.

Press **F2** to rename. The name without its extension is selected. Press F2 again to select everything, and once more to select the extension. Clicking elsewhere keeps a valid new name. Press Escape to keep the old one.

## Delete

| Command | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Move to the Recycle Bin or Trash | Delete | ⌘⌫ | Delete |
| Delete permanently | Shift+Delete | ⌥⌘⌫ | Shift+Delete |

Deleting permanently cannot be undone and always asks first. If a file cannot go to the Recycle Bin, Code GPUI offers to delete it permanently instead. Files with unsaved changes get a separate question.

Set `explorer.confirmDelete` to `false` to skip the question for the Recycle Bin. With `files.enableTrash` set to `false`, Delete is permanent.

## Copy, move and drop

Copies start right away and get a free name, such as `notes copy.txt`. Set `explorer.incrementalNaming` to `smart` to count up a number in the name, or to `disabled` to replace the existing file after a review.

Pasting cut files moves them. You review the names only if one is taken. Moving files by dragging asks first unless you choose **Move and Don’t Ask Again** or set `explorer.confirmDragAndDrop` to `false`. Turn dragging off with `explorer.enableDragAndDrop`.

You can paste files copied in another program, or drop them on a folder. Drop a folder on a workspace root to copy it or add it to the workspace. Existing files are replaced only after a review. A single dropped file opens unless `explorer.autoOpenDroppedFile` is `false`. `explorer.confirmPasteNative` controls the question before a paste.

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
| Open Active Editor in New Empty Workspace | Ctrl+K O | ⌘K O or Ctrl+K O |
| Open New External Terminal | Ctrl+Shift+C | ⇧⌘C or Ctrl+Shift+C |

- **Select for Compare**, then **Compare with Selected** on another file opens a comparison. With two files selected, choose **Compare Selected**. **File: Compare Active File With…** asks for the other file.
- **Open in Integrated Terminal** starts a terminal in the folder. Set `terminal.explorerKind` to `external` or `both` to offer the system’s terminal. Name another program with `terminal.external.windowsExec`, `terminal.external.osxExec` or `terminal.external.linuxExec`.
- `explorer.copyPathSeparator` and `explorer.copyRelativePathSeparator` choose between `/` and `\` in copied paths.

Commands that extensions add stand in the same groups and order as in VS Code. Extensions can also call these commands with a file of their own.

## Not available yet

Undo for file operations, the Open Editors list and a search field inside the tree are missing. Two untitled files cannot be compared.
