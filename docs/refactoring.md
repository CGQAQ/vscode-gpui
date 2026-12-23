# Rename and refactor

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

Put the cursor on a name and press **F2** to rename it everywhere. **Ctrl+Shift+R** lists the other refactorings that an extension offers at the cursor.

## See the changes first

- After **F2**, type the new name and press **Shift+Enter** instead of **Enter**.
- In a list of refactorings or fixes, press **Ctrl+Enter** instead of **Enter**.

**Refactor Preview** opens in the panel with a list of all files and changes. No file changes yet. The preview also opens on its own when an extension wants you to confirm a change.

Take the check off a file or a change to leave it out. A change that an extension wants you to confirm starts without a check. Click a row to compare the file before and after. The comparison contains only what is checked.

| Key in the list | Action |
| --- | --- |
| ↑ ↓ ← → | Move, open and close rows |
| Space | Check a row or take its check off |
| Enter | Compare and go to the comparison |
| Ctrl+Enter | Apply the checked changes |
| Escape | Back to the editor |

**Apply** makes the checked changes. **Discard** changes nothing. Both close the comparisons and bring the panel back to how it was.

Some extensions sort their changes into groups. The button in the title of the panel, or **Group Changes By Type** in the menu of a row, then switches between a list by file and a list by group. A window remembers what you choose.

If you change one of the files while its preview is open, nothing is applied. Start the refactoring again.

## Files that you have not opened

A refactoring that changes several files saves them when it is done. Files that were not open are closed again. Set `files.refactoring.autoSave` to `false` to keep them open and unsaved.

## Settings

| Setting | Default | Effect |
| --- | --- | --- |
| `editor.rename.enablePreview` | `true` | Allow **Shift+Enter** in a rename to show the changes first |
| `files.refactoring.autoSave` | `true` | Save the files that a refactoring changed |
