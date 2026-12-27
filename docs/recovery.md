# What comes back after a restart

Close the window or the app, and open the folder again. It looks as you left it.

## What comes back

| Part | What you get |
| --- | --- |
| Text | All tabs with their cursors, and text that you didn't save. Files without a name too |
| [Comparisons](comparisons.md), [merges](merging.md#close-and-go-on-later) and [lists of changes](changes.md) | The tab, with your changes in it |
| Pictures, sound, video, PDF files and saved searches | The tab |
| [Browser tabs](browser.md) | The page loads again when you look at it |
| [Notebooks](notebooks.md#unsaved-changes) | Your changes, with their outputs up to a size |
| [Terminals](terminal.md#terminals-that-come-back) | Their text and a new shell |
| Pages of extensions | Up to 16, if the extension can bring its page back |
| The window | Groups, sizes, side bars, the panel and [other editor windows](editor-windows.md) |

Undo starts anew. A file that an extension showed in an editor of its own opens there again. A Search Editor that you didn't save keeps its fields, and its results if you changed them.

[What comes back at the next start](window.md#what-comes-back-at-the-next-start) explains which windows open again. Set `workbench.editor.restoreEditors` to `false` to get only text that isn't saved.

## Unsaved text

Code GPUI writes text that you didn't save to its own folder, less than a second after you change it. It isn't encrypted. What you typed after the last copy can be lost if the app or the computer stops suddenly.

When you close the last window, nothing asks you. If other windows stay open, **Keep and Close** keeps the text and **Discard Changes** forgets it.

If another program has changed or deleted the file since, you see your text with a warning. Use **Save As** to keep both.

One session can have up to 256 MiB. Only one window at a time keeps the text of a folder.

## Editors of extensions

Some extensions show a file in an editor of their own, for example an image or a font. If such an editor can make copies, it gets asked for one a quarter of a second after a change. Wait for **Keep and Close**, or save the file. The changes are back when you open the same folder with the same extension.

If the file on the disk has changed meanwhile, you can't save over it. **File → Save As…** writes your version to another file. If the extension is missing, the copy waits.

## Closed editors

**File → Open Recent → Reopen Closed Editor**, or Ctrl+Shift+T (⇧⌘T on macOS), opens the editor that you closed last. The list has 20 entries. Files, pictures, saved searches and Settings stay in it over a restart. Others, such as notebooks, comparisons, browser tabs and editors of extensions, are only there until the window closes. Texts without a name and pages that extensions show are never in it.

## Recent folders and files

**File → Open Recent** has the last ten folders and ten files. Ctrl+R shows up to 100. Ctrl+Enter (⌘Enter on macOS) opens one in a new window. **Clear Recently Opened…** empties the list for all windows. A preview is in the list only after you keep, edit or save it.
