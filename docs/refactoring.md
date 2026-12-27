# Rename and refactor

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

Put the cursor on a name and press **F2** to rename it everywhere. **Ctrl+Shift+R** lists the other refactorings that an extension offers at the cursor.

## See the changes first

- After **F2**, type the new name and press **Shift+Enter** instead of **Enter**.
- In a list of refactorings or fixes, press **Ctrl+Enter** instead of **Enter**.

**Refactor Preview** opens in the panel with a list of all files and changes. No file changes yet. The preview also opens on its own when an extension wants you to confirm a change.

Take the check off a file or a change to leave it out. A change that an extension wants you to confirm starts without a check. Click a row to compare the files before and after. [One tab](comparisons.md) shows all of them and starts at the row. It contains only what is checked.

| Key in the list | Action |
| --- | --- |
| ↑ ↓ ← → | Move, open and close rows |
| Space | Check a row or take its check off |
| Enter | Compare and go to the comparison |
| Ctrl+Enter | Apply the checked changes |
| F3 or Ctrl+Alt+F | [Find a file or a group](lists.md#find-a-name-in-a-tree) |
| Escape | Back to the editor |

**Apply** makes the checked changes. **Discard** changes nothing. Both close the comparison and bring the panel back to how it was.

Some extensions sort their changes into groups. The button in the title of the panel, or **Group Changes By Type** in the menu of a row, then switches between a list by file and a list by group. A window remembers what you choose.

If you change one of the files while its preview is open, nothing is applied. Start the refactoring again.

All of this works for files on [another computer](remote.md), too.

## Files that you have not opened

A refactoring that changes several files saves them when it is done. Files that were not open are closed again. Set `files.refactoring.autoSave` to `false` to keep them open and unsaved.

## Undo

After a change in several files, **Ctrl+Z** in one of them asks whether to undo it in all of these files or only in this one. **Ctrl+Y** makes the change again in all of them without a question. A file that was closed in the meantime opens in a tab, so that you can save it.

This also works for **Replace All** in the Search view and for changes that extensions make in several files.

If you have edited one of the files since then, or a closed one has changed on disk, only the file in front of you goes back. A message names the others. To undo the change everywhere, first undo your later edits in the files that it names. Do this before you press **Ctrl+Z** here, because afterwards each file has a step of its own.

Files that the change created, renamed or deleted go back too: a new file is deleted, a renamed one gets its old name, and a deleted one returns with its contents. If a name is taken again or a new file has other contents by now, a message says so, and only the text in front of you goes back. **Undo this File** leaves all of these files alone.

Cells of a notebook, texts of extensions and files in a window of their own belong to the step as well.

Undo and redo do not save the texts. The step is forgotten when you close the window.

## Settings

| Setting | Default | Effect |
| --- | --- | --- |
| `editor.rename.enablePreview` | `true` | Allow **Shift+Enter** in a rename to show the changes first |
| `files.refactoring.autoSave` | `true` | Save the files that a refactoring changed |
