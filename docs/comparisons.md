# Compare two texts

A comparison shows an original text and a modified one. It opens when you click a change in Source Control, compare a file with its saved version, choose **Compare Selected** in Explorer, or open an entry of the timeline.

Both sides have the letters, line height, tab size and bracket colors of the [text editors](fonts.md) for this language. They also follow the settings of editors for [the wheel, the space around the text and the scroll bars](scrolling.md), and for [selections](selecting.md).

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl** and **⌥** for **Alt**. The settings are also in Settings and can differ for each language of the modified file.

## Choose one or two columns

A comparison has two columns when its editor is wider than 900 pixels. In narrower ones, removed lines are above the added ones. The **…** button in the header has a menu to choose **Inline**, **Side by Side** or **Automatic**. **Compare: Toggle Inline View** switches between them.

A comparison with one column keeps it while you drag an edge to make it wider, so that the lines stay below the pointer. The menu then shows **Inline (Temporary)**. Choose **Automatic** to get two columns, or make the editor narrow again.

Drag the line between the columns to give one side more space. Each side keeps at least 100 pixels. A double-click on the line puts it back in the middle. The next comparisons in the same group of editors have it at the same place until you restart.

| Setting | Default | What it does |
| --- | --- | --- |
| `diffEditor.renderSideBySide` | `true` | Shows two columns |
| `diffEditor.useInlineViewWhenSpaceIsLimited` | `true` | Shows one column in narrow editors |
| `diffEditor.renderSideBySideInlineBreakpoint` | `900` | The width in pixels up to which an editor is narrow |
| `diffEditor.wordWrap` | `inherit` | Wraps long lines like other editors, always (`on`) or never (`off`) |
| `diffEditor.renderIndicators` | `true` | Shows `+` and `−` beside changed lines |
| `diffEditor.hideOriginalLineNumbers` | `null` | With `true`, one column has only the line numbers of the modified text |

## Move through the changes

Press **Alt+F5** and **Shift+Alt+F5**, or use the arrows in the header. **F7** and **Shift+F7** open the changes [as a list of lines](#read-the-changes-line-by-line).

A click chooses the side that commands work with. Its name in the header stands out. **Diff Editor: Switch Side** goes to the other one, and **Open Active Diff Side** (Ctrl+K Shift+O) opens its file. When both sides are files, **Compare: Swap Left and Right Editor Side** exchanges them.

**Tab** and **Shift+Tab** also reach the buttons in the header, and those of a change in a comparison of Git, such as **Stage Hunk**. The buttons beside each other are [one stop with the arrow keys](window.md#move-between-the-parts-of-the-window).

## Read the changes line by line

The Accessible Diff Viewer shows one change after the other as plain lines, for work with a screen reader or only the keyboard. Press **F7** in a comparison, or choose **Open Accessible Diff Viewer** in the **…** menu. It opens at the change after the cursor and covers the comparison.

The first line says which change this is and where: `2/5: @@ -20,1 +20,2 @@` is the second of five, with one line from line 20 of the original text and two lines from line 20 of the modified one. Below it are the removed and the added lines with their numbers, and three unchanged lines on each side. Changes that are close together are shown as one.

| Key | What it does |
| --- | --- |
| **F7**, **Shift+F7** | Next or previous change. After the last one comes the first. |
| **Up**, **Down** | Previous or next line |
| **Escape** | Back to the comparison, with the cursor at the change |
| **Enter**, **Space** | The same, but a removed line puts the cursor in the original text |

A click chooses a line, too. Commands work with the change at that line, such as **Diff Editor: Revert** or **Git: Stage Selected Ranges**. In a tab with several files the viewer shows the changes of one file. Go to another file after you close it.

A screen reader reads each line with its numbers, and a [sound](accessibility.md#sounds-and-announcements) can tell added from removed lines.

## Select, copy and find text

Drag over the text of one side to select it. A double-click selects a word, a third click the line, and a fourth one everything. **Shift** and a click go on from the last place, and a click on a line number selects that line. While you drag above or below the text, it scrolls. Other places with the selected text are marked, as in an editor.

The keys of an editor move the cursor and select in the side that you clicked: arrows, **Home**, **End**, **Page Up** and **Page Down**, with **Ctrl** for words and with **Shift** to select. **Ctrl+A** selects everything there. **Ctrl+C** copies the selection, or the line with the cursor if nothing is selected. **Escape** ends a selection.

A side that you can only read has several cursors, too, to copy from many places. **Alt** and a click add a cursor, or take one away. **Ctrl+Alt+Up** and **Ctrl+Alt+Down** add one in the line above or below. **Ctrl+D** also selects the next place with the same text, and **Ctrl+Shift+L** selects all of them. **Shift+Alt** and a drag select the same columns in all lines. With the keyboard, hold **Ctrl+Shift+Alt** and press an arrow, **Page Up** or **Page Down**. In [Column Selection Mode](selecting.md#select-columns) **Shift** is enough, and on Linux only this mode has keys for it. **Escape** leaves only one cursor. `editor.multiCursorModifier` and `editor.multiCursorLimit` count here as well.

**Ctrl+F** searches in the side with the cursor. **F3** and **Shift+F3** go to the next and the previous match. You can scroll the first lines out from under the box, unless `editor.find.addExtraSpaceOnTop` is off.

In a comparison of Git, the lines with selected text are the ones that **Stage Lines**, **Unstage Lines** and **Revert Lines** work with, also if they belong to several changes. Without a selection these buttons work with the line that you clicked. There **Up** and **Down** alone go from one changed line to the next, unless the cursor is in a side where you can type.

Drag with the middle button to select columns, or [choose what this button does](selecting.md#choose-what-the-middle-button-does).

A right-click has the commands for the text: its definition and references, those of Git and of your extensions, and **Copy**.

## Edit both sides

When the modified side is a text file on your computer, you can type there. If you compare two files, you can also type in the original one: click it, or go there with **Diff Editor: Switch Side**. It is the same text as in the tab of the file, with the same Undo. Suggestions, quick fixes, **Rename Symbol**, several cursors, Find and the right-click menu are those of an editor. The comparison follows while you type, and lines stay beside those of the original.

- **Ctrl+S** saves the file of the side with the cursor. The tab has a dot while there are unsaved changes, and closing it asks about them unless the file is open in another tab.
- Each side has its own Undo.
- In a comparison with Git, the buttons to stage or revert work with the change or the line at the cursor, or with the lines that you have selected. You don't have to save first: **Stage Hunk** and **Stage Line** take the text from the editor, and the file on the disk stays as it is. **Revert Hunk** and **Revert Line** save the file, and Undo brings the text back.
- **Alt+F5** and **Shift+Alt+F5** move the cursor to the next or previous change.
- Drag over the line numbers to select lines.
- The class or function around the text stays at the top, as in other editors. This does not work while unchanged lines are hidden. Set `editor.stickyScroll.enabled` to `false` to turn it off.
- A comparison of files or with Git opens again after a restart, with its unsaved changes.

An extension can put a file of its own on the right, such as the change that an assistant proposes. If the extension takes changes, you can type there, too, and take back single changes with the arrow beside them. The extension gets your text when you save, and usually also when you accept the proposal. If you open such a file in a tab of its own, you edit it there, and the comparison only shows it.

The original can only be read if it is not the file as it is now: a text from Git, the saved version of a file, or an entry of the timeline. It can also only be read in one column. Notebooks can only be read on both sides. In [a list of several files](#see-the-changes-of-several-files-in-one-tab) you can type in the modified side.

## Ask about the code

Both sides have the colors of their language. The language of the modified file also works in the comparison:

- Move the mouse over a name to see what it is, or over an underlined mistake to read the problem.
- Click a name to put the cursor there, and press **F12** for its definition or **Shift+F12** for its references. **Ctrl** and a click do the same as F12.
- **Ctrl** and a click also open an underlined link.
- The other places of a name that you click are marked in the same side, also beside the scroll bar.
- Point at an inlay hint to read more about it. **Ctrl** and a click follow its link.

A place in the file of the side with the cursor stays in the comparison. Other places open in their own tab, and several places open in a list. The status bar shows the line and column of the cursor. Click it to go to a line of that side.

The original side works in the same way when the language knows its text. CSS and HTML also know texts from Git, but JavaScript and TypeScript only know files on your computer. Extensions decide for themselves.

If you cannot type in the modified side and its file has changed in another tab, that side has only its colors. Save the file and open the comparison again, or undo the changes.

## Compare texts without files

**File: Compare New Untitled Text Files** opens two empty documents and their comparison beside them. Paste or type a text into each one. The comparison follows a moment later.

For documents that are open already, [choose both tabs](tabs.md#choose-several-tabs) and then **Compare Selected** in the menu of one. Or use their menus under **Open Editors** in Explorer. Choose **Select for Compare** in the first one, then **Compare with Selected** in the other. One of them can be a file.

## Leave out what does not matter

Spaces and tabs at the start and end of lines do not count as a change. Click **Show Leading/Trailing Whitespace Differences** in the header, or set `diffEditor.ignoreTrimWhitespace` to `false`, to see them. If only such changes exist, the comparison says so and has a link that shows them.

Click **Toggle Collapse Unchanged Regions** to hide lines that are far from a change. A bar shows how many lines are missing. Its buttons show all of them, or more at one end. A double-click on the bar shows all, too. Then a button beside the first line hides them again. **Diff Editor: Show All Unchanged Regions** and **Diff Editor: Collapse All Unchanged Regions** do this for the whole comparison.

You can type then, too. The same lines stay hidden while you do. Arrow keys go over them, and hidden lines come into sight when the cursor goes there in another way: with Find, **Go to Line**, **Ctrl+Home** or Undo.

| Setting | Default | What it does |
| --- | --- | --- |
| `diffEditor.hideUnchangedRegions.enabled` | `false` | Hides unchanged lines |
| `diffEditor.hideUnchangedRegions.contextLineCount` | `3` | Lines that stay before and after a change |
| `diffEditor.hideUnchangedRegions.minimumLineCount` | `3` | Hides no fewer lines than this |
| `diffEditor.hideUnchangedRegions.revealLineCount` | `20` | Lines that one click shows |

## Take a change back

When the modified side is a file on your computer, each change has a button that puts the original lines back. In two columns it is an arrow between them. **Diff Editor: Revert** does the same for the current change.

Nothing is saved yet, and Undo brings the change back. If you cannot type in the modified side, the file opens in a tab of its own for this. If it changed since you opened the comparison, the button only refreshes the comparison.

Set `diffEditor.renderGutterMenu` to `false` to have the button only in two columns, and `diffEditor.renderMarginRevertIcon` to `false` as well to have none.

## Choose how changes are found

| Setting | Default | What it does |
| --- | --- | --- |
| `diffEditor.diffAlgorithm` | `advanced` | `advanced` marks whole words and keeps related lines together. `legacy` looks for the fewest changed lines. |
| `diffEditor.maxComputationTime` | `5000` | Milliseconds until the comparison gives up and shows a rougher result. `0` has no limit. |
| `diffEditor.maxFileSize` | `50` | Megabytes. Larger files count as one change. `0` has no limit. |
| `diffEditor.experimental.showMoves` | `false` | In two columns, [shows which code was moved](#see-what-was-moved) |
| `diffEditor.experimental.showEmptyDecorations` | `true` | Marks the place where the other side has more characters |
| `diffEditor.experimental.useTrueInlineView` | `false` | In one column, shows changed words in one line. The old words are struck through, in front of the new ones. Lines that were added, removed or joined still have rows of their own. While you can type in the modified side, all old lines have. |

## See what was moved

Turn on `diffEditor.experimental.showMoves`, or run **Toggle Show Moved Code Blocks**. In two columns, code that is somewhere else in the modified text gets a frame, and an arrow leads to its new place. The frame and the arrow of the code with the cursor have another color.

A label above each frame says where the code came from or where it went. Click the label to go there. The button beside it puts both places next to each other, and only what was edited in this code counts as a change. Press **Escape**, click the button again or put the cursor somewhere else to see all changes again.

## Code lenses

Set `diffEditor.codeLens` to `true` to see code lenses above the lines of a comparison. They come from the same extensions as in an editor, and a click on one does the same. Two columns show them for both files, one column for the modified file. A [list of several files](#see-the-changes-of-several-files-in-one-tab) has them, too. `editor.codeLens` does not count here.

## Compare in the editor of an extension

Some extensions have an editor of their own for a kind of file. If the extension says that this editor is also for comparisons, both versions open in it side by side. This works for changes in Git, for versions in the **Timeline**, for two files and for comparisons that extensions open. Files that are no text open in such an editor whenever there is one.

- A new or deleted file has only one side.
- **Ctrl+S** saves the file on the right, whichever side you used last. The tab has a dot until then.
- You can change what the old side shows if the extension lets you, but this is not saved.
- If the extension can't show a version, its side says why.
- An extension can also show both versions together, such as the [preview of Markdown](markdown.md#compare-previews) does. If it can do that in one page and in two, `diffEditor.renderSideBySide` decides, as for texts.
- The comparison can move to [another window](editor-windows.md), and it opens again after a restart.

`workbench.diffEditorAssociations` chooses another editor. The longest pattern that fits counts, and `default` compares the texts:

```json
"workbench.diffEditorAssociations": {
  "*.sheet": "default",
  "*.plan": "publisher.planEditor"
}
```

This setting comes before `workbench.editorAssociations`. An editor that isn't meant for comparisons is only used if `workbench.diffEditorAssociations` names it. Both files need the same editor. Otherwise their texts are compared.

**Reopen Editor With…** shows the comparison in front in another editor: as text, as images, or as pages of an extension. It lists the editors that can show both files. Unsaved text gets a tab of its own if the other editor is not for text.

The end of the list has two ways to choose the usual editor for files with the same ending. **Configure default editor** is for files and their comparisons, and **Configure default editor (diff only)** only for comparisons.

## See the changes of several files in one tab

One tab can show the changes of many files, one below the other: [a group in Source Control](changes.md), [a commit](graph.md), [a stash](branches.md), [a refactoring](refactoring.md) or a list of an extension. Each file has a header with its icon, name and folder, the number of added and removed lines, and a letter: **A** for a new file, **D** for a deleted one and **R** for a renamed one, which also shows its old name. The header of the file at the top stays in sight while you scroll.

Files are read when they come into sight, so a list can have thousands of them. Unchanged lines are hidden, and the bars in their place work as described above. The other settings for comparisons count here too. `editor.padding.top` and `editor.padding.bottom` add space above and below each file. The whole list has one scroll bar, and the wheel always moves it smoothly.

- **Alt+F5** and **Shift+Alt+F5** go through the changes of all files. After the last file they begin again with the first one.
- Click a header, or press **Enter**, to close or open a file. **Collapse All Diffs** and **Expand All Diffs** do it for all of them.
- A click on the name in the header, or on the button at its right end, opens the file.
- Click a line to [select and copy text](#select-copy-and-find-text) there. The keys go to the text until you click a header.
- Click the modified side to type in it, if it is a file on your computer. It becomes [an editor](#edit-both-sides), and you can go on in another file with another click. Staged changes, commits and stashes can only be read.
- **Ctrl+F** searches in the side of the file that you clicked.
- A file with unsaved changes gets a tab beside the list after a moment. So the list closes without a question, and the changes are still there after a restart.
- The arrow between the columns takes a change back, as in other comparisons.
- Drag the line between the columns to move it in all files. Choose **Resize All Diffs Together** in the **…** menu to give each file a line of its own.
- The list follows edits in other tabs and changes by other programs. **Save** saves all files of the list that have unsaved edits, and **File: Revert File** takes the edits of all of them back.

Pictures and other data have a button that opens a comparison of their own. The tab opens again after a restart.

### The list of files

The files stand in a list beside their changes, each with the letter of what happened to it. The changes have the same order, and the list marks the file that you see.

- Click a file to go to its changes. A double click also puts the cursor there.
- **Multi Diff Editor: Focus File List** goes to the list with the keyboard. The arrow keys, **Home**, **End** and typed letters choose a file, and **F3** [finds a part of a name](lists.md#find-a-name-in-a-tree). **Space** shows its changes, and **Enter** goes to them. **Tab** goes to the buttons in the header of this file.
- **Alt+F1** in the list opens its help.
- **Toggle Files** at the end of the toolbar hides the list or shows it again. The arrow beside it has a menu to choose **View as List** or **View as Tree**, which shows the folders, and **Left** or **Right**.
- Drag the edge of the list to change its width. A double click on the edge takes the usual one.

These choices count for all such tabs and all windows of a profile.

| Setting | Default | What it does |
| --- | --- | --- |
| `multiDiffEditor.experimental.variant` | `cards` | `cards` has space around each file. `noCards` shows one list from edge to edge. |
| `multiDiffEditor.syncSplitView` | `true` | The line between the columns moves in all files of a tab together |

An extension opens such a tab with the command `vscode.changes`, also for documents of its own. The tab shows a document again when the extension changes it. With the proposed API `scmMultiDiffEditor` an extension can show a group of its source control in one tab, and the list follows the group. `TabInputTextMultiDiff` tells extensions which files a tab compares.

## Limits

- You cannot type in a side that is not a file, or in the original while the comparison has one column. Open the document to edit it.
- In one column, the original lines have no inlay hints.
- **Reopen Editor With…** does not work for one file in a list of several files.
- Each side can have up to 50 MB and 1,000,000 lines, whatever `diffEditor.maxFileSize` says. A text from an extension can have 16 MB.
- The [merge editor](merging.md) and comparisons inside other views do not use the settings on this page.
