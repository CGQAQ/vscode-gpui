# Open files

## Files that can't be shown

When a file can't be shown as text, its tab says why and offers what helps:

| Reason | Buttons |
| --- | --- |
| The file does not exist. | **Create File** makes an empty file, along with missing folders. The tab also opens the file as soon as another program creates it. |
| It is a folder. | **Open Folder** opens it in a new window. **Reveal Folder** selects it in Explorer when it is part of the workspace. |
| It is very large. | **Open Anyway** opens it once. **Configure Limit** goes to the setting for the limit. |
| It is binary or has an unexpected encoding. | **Open Anyway** asks for the editor to use. **Choose Encoding** opens text that is not in the usual encoding. |

`workbench.editorLargeFileConfirmation` is the size in MB from which the editor asks, 1,024 by default. The text editor opens files up to 16 MB, whatever this setting says.

Editors of extensions that open a file by default come first. For other binary files, set `workbench.editor.defaultBinaryEditor` to the ID of an editor, or to `default` for the text editor. Leave it empty to choose each time.

A binary file that you open as text shows its first megabyte. It can't be changed or saved, because that would damage the file.

## Undo after closing

A file that you close and open again keeps its undo steps, as long as it did not change on disk. This works until you close the window. Set `files.restoreUndoStack` to `false` to forget them.

## Differences from VS Code

- VS Code shows a dialog instead of the page in some cases. Code GPUI always shows the page.
- Tabs with such a page do not come back after a restart.
- VS Code lets you change a binary file as text.
