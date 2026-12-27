# Open files

Images open in an [image preview](images.md), sound and videos in a [player](sound-and-video.md), and PDF files in a [viewer](pdf.md).

## Create a file

**File > New File…** lists what you can create: a text file, and the kinds that extensions add. Type a name such as `notes.md` to create a file with that name. A dialog then asks for the folder.

Or double-click where there are no editors: beside the texts of the start page, in an empty group, or behind the last tab. A middle click in an empty group closes it.

## Drop files and folders

Drop files from another program on an editor to open them there. Drop a folder or a `.code-workspace` file to open that instead. Several folders become one workspace. An Explorer without a folder takes them as well.

## Where dialogs start

Dialogs for files start in the folder of the last file that you used, then in the workspace. When nothing is open, they start in the folder of `files.dialog.defaultPath`, or in your home folder. This setting works only in user settings.

On macOS and Linux, the dialog of the system decides itself where it starts when you open files. Only the one for saving gets the folder. On Windows and in the list in the window, all dialogs start there.

## Choose files without the dialog of the system

Set `files.simpleDialog.enable` to `true` to choose files and folders in a list inside the window.

- Type the start of a name to select it, and press Enter to open the folder or choose the file. You can also paste a whole path.
- The first row, `..`, goes up one folder. `~` goes to your home folder.
- The button with the eye hides names that start with a dot. This stays until you change it back.
- If you save over an existing file, the list asks first. Press Enter for yes or Esc for no.

The path at the start is not selected, so you can type a name right away. Set `files.simpleDialog.selectInitialPath` to `on` to select it. The list chooses one file or folder at a time.

## Files that can't be shown

When a file can't be shown as text, its tab says why and offers what helps:

| Reason | Buttons |
| --- | --- |
| The file does not exist. | **Create File** makes an empty file, along with missing folders. The tab also opens the file as soon as another program creates it. |
| It is a folder. | **Open Folder** opens it in a new window. **Reveal Folder** selects it in Explorer when it is part of the workspace. |
| It is very large. | **Open Anyway** opens it once. **Configure Limit** goes to the setting for the limit. |
| It is binary or has an unexpected encoding. | **Open Anyway** asks for the editor to use. **Choose Encoding** opens text that is not in the usual encoding. |

`workbench.editorLargeFileConfirmation` is the size in MB from which the editor asks, 1,024 by default. The text editor opens files up to 50 MB, whatever this setting says.

Editors of extensions that open a file by default come first. For other binary files, set `workbench.editor.defaultBinaryEditor` to the ID of an editor, or to `default` for the text editor. Leave it empty to choose each time.

You can change and save a binary file that you open as text. A sign stands for each byte that is no letter, and saving writes these signs into the file. This usually breaks pictures and programs. As long as you change nothing, the file keeps its bytes.

Tabs with such a page come back after a restart. So does the tab of a file that is gone by then.

## Large files

A file with more than 300,000 lines or 20 million characters opens without colors, folding, Sticky Scroll, code lenses and marks for the word at the cursor, and its lines don't wrap. So it uses less memory, and typing stays fast. A message says so and has two buttons:

- **Don't Show Again** hides this message for all files.
- **Forcefully Enable Features** sets `editor.largeFileOptimizations` to `false`. Close the file and open it again to get its colors and the other features. You can also set this for one language, for example `"[log]": { "editor.largeFileOptimizations": false }`.

Extensions can still read and change such a file.

## Change the kind of editor

Some extensions bring their own editors, for example for images or tables. **Reopen Editor With…** lists all that can show the file. It also works for a new text without a name, and then lists the editors of all extensions, because no name tells which ones fit. After **Save As** in the editor of an extension, the usual editor for the new name opens.

**Toggle Editor Type** changes to the next one without the list. **Reopen Editor with Text Editor** always goes to the text. Both appear in the Command Palette while a file is open. They don't change notebooks into text.

Editors of extensions can be split like texts. The page and the text of a file can also stand beside each other, for example with **Reopen Editor With…** after a split. Both show changes at once, and you save them only once. Some extensions allow just one page for each file. Splitting then moves the page to the other group.

These editors come back with their tabs when you open the folder again, and after extensions have restarted. A tab asks its extension for the page when you first look at it. If the extension is missing, the tab shows the text of the file, or says why it has none. It gets its page as soon as the extension runs again. An extension decides what a page remembers, such as the place in a long file.

An extension can limit the size of the files that its editor opens by itself. Larger ones open as text, and the list of notifications says why. **Reopen Editor With…** still offers the editor. Some editors only appear while a condition of the extension is met, for example a setting.

An extension can also open an empty document that has no file yet. **Save** asks for its place.

## Files that extensions bring

Some extensions show files from a server or from inside an archive. They open in tabs like others. You can edit and save them if the extension allows it, and **Save As** makes a copy on your computer. They have no entries in the [local history](local-history.md), and changes that you didn't save don't come back after a restart. If the window shows a [folder of the extension](virtual-folders.md), its files have both.

## Undo after closing

A file that you close and open again keeps its undo steps, as long as it did not change on disk. So do the texts of the cells in a notebook, but not steps that add, move or delete cells. This works until you close the window. Set `files.restoreUndoStack` to `false` to forget them.

## Differences from VS Code

VS Code shows a dialog instead of the page in some cases. Code GPUI always shows the page.
