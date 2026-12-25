# Breadcrumbs

The row above the text of a file shows where you are: the folders, the file and the symbols around the cursor, such as a class and a method in it. If the cursor is in no symbol, the row ends with `…`. Files show symbols when an extension provides them. Files that an extension fetches from elsewhere show their name and symbols, but no list of folders.

## Go somewhere else

Click a part to open a list below it. Click it again, or press Escape, to close the list.

- Folders and files list what is beside them. Click a folder in the list to open it in place. Click a file to open it. In a workspace with several folders, the first part lists them.
- Symbols list all symbols of the file. While you move through the list with the keyboard, the editor shows the selected symbol. Escape brings back the lines you were at. Click a symbol or press Enter to go to it.

Drag a part to use it somewhere else: the file or a symbol to another editor or between tabs, or a folder to a terminal, which gets its path.

## Use the keyboard

On macOS, use Cmd where this table says Ctrl, unless it says something else.

| Key | Action |
| --- | --- |
| Ctrl+Shift+. | Open the list of the last part. If breadcrumbs are off, this turns them on |
| Ctrl+Shift+; | Go to the last part without opening its list |

These keys work on a part whose list is closed:

| Key | Action |
| --- | --- |
| ← and → | Go to the previous or next part |
| Enter or ↓ | Open the list |
| Space or Ctrl+Enter | Go to the symbol or the file. On a folder, open the list of the next part |
| Escape | Go back to the editor |

These keys work in a list:

| Key | Action |
| --- | --- |
| ↑, ↓, Page Up, Page Down, Home and End | Go to another row |
| ← and → | Close or open a row |
| Letters | Go to the row whose name starts with them |
| F3 or Ctrl+Alt+F | [Find a part of a name](lists.md#find-a-name-in-a-tree) in the rows |
| Enter | Open the row and close the list |
| Ctrl+Enter | Open the row to the side |
| Ctrl+← and Ctrl+→ | Open the list of the previous or next part. On macOS, use Option |

**View: Copy Breadcrumbs Path** copies the names of the symbols, such as `Robin.sing`. The menu of the active tab has it too.

Ctrl+Shift+. was the key of **Replace with Next Value**. As in VS Code, that command now needs a key of your own in files with breadcrumbs.

## Use another editor for a file

Some files have several editors. An SVG file opens as a picture or as text, and extensions bring editors for other files. The name of the editor is then on the right above the file. Click it to use another one, or to choose which one opens files like this from now on. That choice goes to [`workbench.editorAssociations`](images.md#other-editors).

`workbench.editor.hiddenEditorTypes` leaves editors out of the list by their IDs, and `breadcrumbs.showEditorType` hides the name.

## Choose what the row shows

**View: Toggle Breadcrumbs** hides the row or shows it. The View menu has it under **Editor Appearance**.

| Setting | Values |
| --- | --- |
| `breadcrumbs.enabled` | Whether the row is there |
| `breadcrumbs.filePath` | `on` shows the folders and the file, `last` only the file, `off` neither |
| `breadcrumbs.symbolPath` | `on` shows all symbols around the cursor, `last` only the innermost one, `off` none |
| `breadcrumbs.symbolSortOrder` | Sort the list of symbols by `position`, `name` or `type` |
| `breadcrumbs.icons` | Icons in front of files and symbols |
| `breadcrumbs.symbolPathSeparator` | The text between names that **Copy Breadcrumbs Path** copies |
| `breadcrumbs.showEditorType` | Whether the name of the editor is on the right, for files that have several |
| `breadcrumbs.showInUntitledFiles` | Whether new files that you have not saved show symbols too. It is off at first. |
| `breadcrumbs.showClasses`, `breadcrumbs.showMethods` and so on | Which kinds of symbols the row and its lists show. Hiding a kind also hides what is in it |

All of these can have other values for one language.
