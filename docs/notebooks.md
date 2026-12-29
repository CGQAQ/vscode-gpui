# Native notebooks

## Jupyter notebooks

A file that ends in `.ipynb` opens as a notebook. The app reads and writes it with the `ipynb` extension of Code - OSS, so ids of cells, metadata, attachments and the indentation of the file stay as they are. If the file can't be read, a page tells why. **Open in Text Editor** shows its text.

To run cells, load an extension that has a kernel for Jupyter. The app has none of its own.

**File → New File… → Jupyter Notebook** starts a new one.

**View: Reopen Editor With…** switches between the notebook and the text of its file. After a restart, a notebook opens as a notebook again.

Set `codeGPUI.notebooks.enabled` to `false` to open these files as text, or name [another editor](#which-files-open-as-notebooks) for some of them. In Restricted Mode they open as text too. A link with a line number also opens the text.

The number of the last run stands in brackets before a cell, such as `[3]`. A cell that a kernel could count but that never ran has `[ ]`.

## Unsaved changes

What you did not save in a notebook is there again after a restart or a crash: the cells, their order, their metadata and outputs, also in a notebook without a file. The file stays as it is until you save. Undo starts anew, and so does the kernel. `files.hotExit` decides when the app asks before it closes, see [Windows](window.md).

An open notebook goes along when Explorer or an extension gives its file or a folder above it another name. Its cells, their outputs, the kernel, unsaved changes and the steps for **Undo** stay. Cells that run have to finish first.

An open notebook follows its file. When another program writes the file, the cells change after about a second. Cells with the same text stay as they are and only get the new outputs, so your cursor and your place on the page stay. This waits as long as a cell runs or you have changes that are not saved.

If the file and your cells both have changes, saving asks whether to overwrite the file. **File: Revert File** goes back to what is in the file.

Notebooks whose outputs have more than 10 MB together are too large for this. The app tells you before such a window closes. `notebook.backup.sizeLimit` sets another limit in KB, or none with `0`.

Notebooks on [other computers](remote.md#what-works) and in [folders of extensions](virtual-folders.md) work the same way. What you did not save waits on your own computer.

Extensions read notebooks, so nothing comes back in Restricted Mode or with extensions disabled. A message names the notebooks, and their changes wait. If only the extension for a notebook is missing, a page tells so. **Discard Changes** there forgets what was not saved.

## Which files open as notebooks

Extensions bring notebooks for other files. Such a file opens as a notebook by itself, also if its content is no text. If several extensions have a notebook for it, the first one opens. Some only open when you ask for them.

Run **View: Reopen Editor With…** to choose another notebook or the text. The choice stays with the tab, also after a restart. The [name of the editor](breadcrumbs.md#use-another-editor-for-a-file) above the text can set the default for all files of a kind, and so can a setting:

```json
"workbench.editorAssociations": {
  "*.gpnb": "gpui.text-notebook",
  "*.ipynb": "default"
}
```

`default` is the text editor. The longest matching pattern wins. **Reopen Editor With…** shows the ID of each editor beside its name.

A file that you name when you start the app shows its text until the extensions are known. Then it changes to its notebook, unless you typed something meanwhile.

## Other notebooks

The [Text Notebook extension](../examples/notebook-extension) contributes a `.gpnb` serializer and an uppercase text controller using the public VS Code APIs. Its controller transforms text without evaluating it.

Build the host first, then open a scratch copy.

```sh
scratch=$(mktemp -d)
cp examples/notebook-extension/hello.gpnb "$scratch/notes.gpnb"
cargo run --locked -- "$scratch" "$scratch/notes.gpnb" --extension examples/notebook-extension
```

1. The file opens as a notebook. **Notebook: Open Notebook…** in the command palette opens others.
2. Select the code cell, press **Enter** to edit it, and press **Shift+Enter** or click **Run**. If more than one compatible controller is available, select a kernel. **Stop** forwards cancellation to the controller.
3. Use **+ Code** or **+ Markdown** to insert a cell below the current cell. **Delete** removes a cell. **⌘S** saves through the extension serializer. The editor checks for external modifications before replacing the file.
4. Choose **File → Save As…** and give the copy a new name matching the same notebook type, such as `results.gpnb`. The copy takes the original tab’s place and keeps the selected cell ranges. Subsequent saves update the copy. The original file remains unchanged.

To start from scratch, choose **File → New File…**, which has an entry for each kind of notebook, or run **Notebook: New Notebook…**. If several notebook types are available, pick one. Add a cell and save to choose a destination. Cancelling the dialog leaves the draft open. Extensions can create a draft with `workspace.openNotebookDocument(type, data)` or omit the data for an empty notebook.

Some extensions have files of their own, for example on a server. A notebook there opens, runs and saves like one on your disk. After a restart, open it again from the extension. If it has changes that you did not save, it comes back by itself.

Finish running cells before using Save As. Choose an existing folder on a filesystem that supports hard links. This lets the host publish the complete file without overwriting a destination created while the serializer was running. If the notebook changes while saving, the original stays open.

Only run code with a kernel and workspace you trust. The app does not execute cells when you open a notebook.

## A notebook is a file too

What works with the file of the active editor also works while a notebook is in front:

- [commands for a file](explorer.md#commands-for-a-file) such as **Copy Path of Active File**, and its entries in the menu of the tab
- the folder in which a new terminal starts, also an external one
- variables such as `${file}` in [tasks](tasks.md), launch configurations and settings. For a comparison they mean the newer file.
- the name of the window and [names of tabs](tabs.md), with your own patterns for them

Extensions can add buttons above a notebook and entries to the menu of its tab, with conditions such as `resourceExtname == .ipynb` or `activeEditor == 'workbench.editor.notebook'`. A command gets the address of the notebook.

**Git: Close All Unmodified Editors** keeps notebooks that Git knows as changed. A commit asks about notebooks with unsaved changes, as it does for texts.

## Coverage

GPUI owns the tab, cell editors, selection and output previews. Code - OSS supplies notebook documents, cell text documents, change events, serializers, kernel associations and execution events. Native edits go to the host in order. A late save response cannot clear new edits. The host retains metadata and binary output items for serialization and respects transient fields.

Local files up to 64 MiB open as notebooks.

## Outputs

A cell shows up to 500 outputs, one below the other.

- Printed text and errors have the colors that the program chose. Text that a program prints over an earlier line replaces that line.
- Web addresses are links. A question comes before the browser opens. Paths of files are links as well, and a click opens the file at its line.
- In the stack of an error, the number of a line leads to that line in its cell or file.
- PNG and JPEG images, with [their color profiles](images.md), Markdown and LaTeX are drawn by the app, with [formulas](markdown.md#formulas) and [diagrams](markdown.md#diagrams). An image can have up to 8 MiB and 4096 × 4096 pixels, and a text up to 256 KiB. When you compare notebooks, formulas and diagrams in outputs show their source.
- HTML, SVG and JavaScript run in a page of their own, like the outputs of [extension renderers](#extension-renderers). They need a trusted workspace. Up to eight pages are open at a time, those nearest to what you see. Others show their text.
- If nothing here can show an output, it says so. **Search Marketplace** below it looks on Open VSX for extensions that can.

Move the mouse over an output and click **…**, or right-click it, for its actions. With the keyboard, go into the outputs and press **Tab** until **…** has a frame, then **Enter**:

| Action | What it does |
| --- | --- |
| **Change Presentation** | Show the output in another form, if it has several. Outputs that come later take this form too, until the notebook closes. If there is a form that the extensions for Jupyter can show, the last entry finds them. |
| **Copy Cell Output** | Copy its text or image |
| **Open Cell Output in Text Editor** | Open all of its text in a new editor |
| **Save Image** | Save a PNG, JPEG or SVG image as a file |
| **Open in Output Preview** | Show the output in a tab of its own, beside the notebook. There is one such tab. The action is only there with the line `"notebook.output.openInPreviewEditor.enabled": true` in `settings.json`. |
| **Show Empty Outputs** | Outputs with nothing to see take no place, except for the first one of a cell. This shows them. |
| **Clear Cell Outputs** | Remove all outputs of the cell. The first output has it. If you turn off `notebook.consolidatedOutputButton`, it is a button above the cell. |

These are in the command palette as well. Those for one output work there on the output you clicked last in the selected cell, or on its first one. **Notebook: Save Mimetype Display Order** writes the forms you chose to `notebook.displayOrder`.

An output can have several forms. The app shows the first one of `notebook.displayOrder` and then of its own order. While the window serves a [screen reader](accessibility.md#screen-readers), its own order begins with forms that can be read: Markdown and formatted JSON come before web pages, and plain text before pictures.

Go into the outputs of a cell with the keyboard and press **Ctrl+A** (⌘A) to select all of them. **Ctrl+C** (⌘C) then copies their texts together. A single image is copied as an image. In a text field of a web page, **Ctrl+A** selects the text of the field.

### Cells that fail

Some kernels tell the place in the text where a cell failed. The app underlines it and lists the error under **Problems**, until the cell runs again, its text changes or its outputs are cleared. Select the cell in the list and press **Ctrl+.** (⌘.), or use **Notebook: Show Cell Failure Actions**, to go to that place and see the fixes that extensions have for it. Turn this off with `notebook.cellFailureDiagnostics`.

## A notebook in several editors

**Split Editor**, **Open to the Side** and dragging a tab into another group while you hold **Ctrl** (⌥ on macOS) give a notebook one more editor. All of them show the same cells and outputs. They have the same kernel, the same unsaved changes and the same steps for **Undo**. If you type in one, the others show it at once.

Each editor has these for itself:

- the selected cells and the cursors in their texts
- the place in the list
- folded sections, folded lines, collapsed inputs and outputs, and line numbers
- Markdown cells that are open for editing
- **Find**
- the web pages of outputs. What you fill in on such a page stays in that editor.
- the form of an output, if you change it with **Change Presentation**. The output can be a table in one editor and plain text in the other. When the cell runs again, both show the form that you chose last.

A new editor starts at the place of the one that you split. A new cell, or cells that you move, are selected in all editors.

Closing an editor asks about unsaved changes only if it is the last one of the notebook. If you open the notebook again in the same group, or start the app again, each editor is where it was. With `workbench.editor.sharedViewState`, a group without a place of its own takes that of another one.

**Save As…** gives the new file to all editors if the notebook had no file. Otherwise only the editor in front goes to the new file. The others show the old one without the changes.

### For extensions

`workspace.openNotebookDocument` reads a local notebook without a tab. `window.showNotebookDocument` opens an editor in the column that you name, or goes to the one that is there. `window.visibleNotebookEditors` has an entry for each editor on the screen, and `window.activeNotebookEditor` is the one with the focus. The first selection determines the active cell, and `revealRange` scrolls to the start of the requested range.

`window.activeTextEditor` is the editor of the selected cell, also while the keyboard is in the list of cells. A Markdown cell has one only while you edit it.

## Layouts

The gear above a notebook has a menu for its look: line numbers, breadcrumbs, and the side of the buttons of a cell. **Customize Notebook Layout** in it lists all settings that change how notebooks look. **Notebook: Customize Notebook Layout** does the same from the command palette.

The command `notebook.setProfile` changes eight of these settings at once. Its argument is a name in `profile`:

| Name | Look |
| --- | --- |
| `default` | Buttons for new cells in the toolbar and between cells, those of a cell at its right |
| `jupyter` | Buttons for new cells only in the toolbar, those of a cell at its left |
| `colab` | No toolbar, no status bars of cells, and a border around the selected cell |

For example, this line in `keybindings.json` gives a layout a shortcut:

```json
{ "key": "ctrl+alt+l", "command": "notebook.setProfile", "args": { "profile": "jupyter" } }
```

With `notebook.experimental.openGettingStarted`, a walkthrough with the three layouts opens beside the first notebook. **Notebook: Select between Notebook Layouts** opens it again.

**Notebook: Reset Notebook Webview** starts all web pages among the outputs again, also those that failed.

## Toolbar actions

The toolbar above the cells has these buttons:

| Button | What it does |
| --- | --- |
| **Code**, **Markdown** | Add a cell below the selected one |
| **Run All** | Run all cells |
| **Clear All Outputs** | Remove the outputs of all cells. It is there if the notebook can have a kernel. |
| **Go To** | Go to the cell that runs, or to the one that failed last. It is there while such a cell exists, until another cell runs without an error. |
| **Select All** | Select all cells |
| **Stop** | Interrupt the kernel while cells run. If the kernel cannot be interrupted, this cancels the cells instead. |

At the right are the variables and the kernel. **More Notebook Actions** (…) has the buttons that do not fit and commands for the look of the notebook. Right-click the toolbar to show or hide the breadcrumbs and the headings that stay at the top. Hover over an icon for its label. `notebook.globalToolbarShowLabel` decides whether the names are beside the icons.

Extensions add commands with `notebook/toolbar`. Navigation actions appear after the buttons of the app and status actions sit at the right edge. Secondary commands and actions that do not fit are in **More Notebook Actions**.

Extensions can use conditions such as `notebookType == gpui.text-notebook`, `notebookCellType == code`, `notebookKernelSelected` and `!notebookHasRunningCell`. The command receives a context object with `ui: true`, `source: 'notebookToolbar'` and the active notebook’s URI in `notebookEditor.notebookUri`. The host checks the active notebook and command availability again after extension activation.

Each cell heading can show its own extension actions from `notebook/cell/title`. Groups starting with `inline` appear before **Delete**. Secondary commands and actions that do not fit are in [the menu of the cell](#the-menu-of-a-cell). Clicking a cell action keeps the current selection and passes that row’s original `NotebookCell` to the extension.

The host evaluates cell conditions separately for each row, including the cell type, language, focus, execution state and outputs. Rows with the same actions share a menu. The host discards stale clicks if the row moves, the notebook changes or the command becomes unavailable.

## Cell status bars

Extensions can register a `notebooks.registerNotebookCellStatusBarItemProvider` for a notebook type or `*`. Its items appear below the cell editor, with higher priorities nearer the left or right edge. Hover for a tooltip or click to run a command. Commands without arguments receive the original `NotebookCell`. Explicit arguments stay in the extension host.

GPUI reports the cells on screen through `NotebookEditor.visibleRanges` and `window.onDidChangeNotebookEditorVisibleRanges`. The host refreshes visible items on cell changes and provider events, cancels outstanding requests as cells leave the viewport and releases cached actions when the provider or notebook closes.

Set `notebook.showCellStatusBar` to `visible` (default), `hidden` or `visibleAfterExecute`. The last option shows status items during execution and after a recorded success or failure. With `hidden`, the headings of cells don’t say how a run went either.

## Select and run cells

Click a cell heading to select it. Shift-click another heading to extend the selection. Use ⌘-click on macOS or Ctrl-click on Windows to toggle individual cells. Combine the modifier with Shift to add a range. **Select All** selects the entire notebook.

Press **Ctrl+Enter** or click **Run Selected** to send the selected code cells to one kernel, once each in document order. Markdown cells are skipped, and so are cells in a language that the kernel does not know. **Stop Selected** forwards cancellation for running cells in the selection. **Delete Selected** removes all selected cells, including Markdown cells. The app asks before it deletes a cell that runs.

The heading of a cell says how its last run went and how long it took. While a cell runs, the time goes on. Move the mouse over it to see when the run was, or set `notebook.cellExecutionTimeVerbosity` to `verbose` to always see it. This is not saved with the notebook.

**Notebook: Select Kernel…** lists the kernels for this kind of notebook. A notebook can have cells in several languages, even if the kernel knows only one of them. The selected one comes first, then those you used last. The next time a notebook opens, it has the same kernel again. **Developer: Clear Notebook Kernels MRU Cache** forgets the order of the list.

Drag the heading of a cell to move it, or several if they are selected. Hold **Ctrl** (⌥ on macOS) when you let go to copy instead.

Extensions can use `NotebookEditor.selections` and `window.onDidChangeNotebookEditorSelection` with multiple ranges. End indexes are exclusive. Inserting or removing other cells keeps surviving selected cells selected, even when that splits a range.

## Breakpoints in cells

A program can stop in a cell as in a file, if an extension brings a debugger for the language of the cell. Such cells have room for breakpoints on the left. Click there, or press **F9** for the line of the cursor. Conditions, messages and places inside a line work too, see [Breakpoints](debugging.md#breakpoints). The command that runs a cell with the debugger comes from the extension.

When the program stops, the page scrolls to the line, and the cell gets the cursor. The cell shows values at the ends of its lines, answers when you rest the mouse on a name, and shows an exception below the line that caused it. While the program waits, the heading of the cell does not say how long it runs.

**Run and Debug** names a cell by its notebook and its place on the page, such as "plan.ipynb • Cell 3". Breakpoints go along when you move a cell, and go away when you delete it. When you open the notebook the next time, they are there again. If another program changed the order of the cells meanwhile, they are in the cells that have their places now.

## Work with the keyboard

A notebook has two modes. In the list you select whole cells, and letters are commands. In the text of a cell you type. A notebook opens in the list. The app uses the commands, keys and conditions of VS Code.

| Key | In the list | In the text of a cell |
| --- | --- | --- |
| **Enter** | Edit the cell | Type a line break |
| **Escape** | Select one cell instead of several | End the selection, then go back to the list |
| **Up**, **Down** | Select the cell above or below | At the first or last line, go on to the next cell. The next press goes through a formatted Markdown cell |
| **Shift+Up**, **Shift+Down** | Select several cells | Select text |
| **Ctrl+Home**, **Ctrl+End** (⌘↑, ⌘↓) | First or last cell | Start or end of the text |
| **Page Up**, **Page Down** | Select a cell one page further | Move one page, as high as the notebook |
| **Ctrl+Shift+Down** (⌃⌘↓) | Go into the outputs of the cell | Same |
| **Ctrl+Enter** | Run the selected cells | Run the cell |
| **Shift+Enter** | Run, then select the next cell | Same |
| **Alt+Enter** | Run, then insert a cell below | Same |
| **Y**, **M** | Change to code or Markdown | |
| **D D**, **Delete** (⌘⌫) | Delete | |
| **Ctrl+C**, **X**, **V**, **Ctrl+Shift+V** (⌘) | Copy, cut, paste below, paste above | Copy, cut and paste text |
| **Ctrl+Z**, **Ctrl+Y** (⌘Z, ⇧⌘Z) | Undo or redo a change to the cells | Undo or redo typing |
| **Alt+Up**, **Alt+Down** | Move the cell | Move lines |
| **Shift+Alt+Up**, **Shift+Alt+Down** | Copy the cell | Copy lines |
| **Left**, **Right** | Fold or unfold a section | |
| **Ctrl+K Ctrl+C** (⌘) | Collapse or expand the text | Comment |
| **Ctrl+/** (⌘/) | Comment the selected cells, or take the comments out | Comment lines |
| **Shift+Alt+F** (Linux: **Ctrl+Shift+I**) | Format all cells | Format the cell |
| **Ctrl+K T**, **Ctrl+K Y** (⌘) | Collapse the output, or make it scroll | |
| **Alt+Delete** | Clear the output | |
| **Ctrl+K Ctrl+Shift+\\** (⌘) | | Split the cell at each cursor |

With **Shift+Enter** on the last cell, a new one of the same kind appears. On Windows, **Ctrl+Alt+Enter** also runs a cell. On macOS, **⌘Enter** in the list inserts a code cell below, and **⇧⌘Enter** inserts one above. Elsewhere, **Ctrl+Shift+Enter** inserts one above.

When outputs have the keyboard, the arrow keys, **Page Up**, **Page Down**, **Home** and **End** scroll them. **Escape** goes back to the list, **Ctrl+Shift+Up** (⌃⌘↑) to the text of the cell, and **Ctrl+Down** (⌃⌘↓) to the next cell. On Windows, **Ctrl+Down** goes into outputs too. A web page in an output has all other keys for itself.

### Long cells

A cell is as tall as its text, and the notebook scrolls. The page follows the cursor while you move it, type or select text, and it goes to the line itself when you search, choose a symbol or follow a link. Only a text with more than 1,000 rows scrolls in its cell.

Long lines have a scroll bar below the text. Press **Alt+Z** (**View: Toggle Word Wrap**) in a cell to continue its lines in the next row, or use the setting `editor.wordWrap` for all cells, also with [a column](line-display.md#long-lines). `"[python]": { "editor.wordWrap": "on" }` is for the cells and files in one language.

### Long notebooks

A notebook with thousands of cells scrolls like one with a few, because the app only lays out the cells near the page. It guesses the height of the others, so the scroll bar can move a little when you get to them. What you see stays where it is, also when a cell above it gets longer or another program adds one there.

The app still keeps the text and the outputs of all cells in memory.

### Fold lines in a cell

Code in a cell [folds like code in a file](languages.md#fold-code): with the arrows that appear while the mouse is beside the text, and with the commands that fold and unfold lines while the cursor is in the cell. The cell gets as small as what is left of its text. When a search, a link or a symbol leads to a folded line, it opens.

A second editor of the notebook starts with the same folds and then has its own. They are still there when you open the notebook again. The box of an interactive window doesn't fold, and with `"editor.folding": false` in `notebook.editorOptionsCustomizations` no cell does.

### Settings for the editors in cells

Cells follow the `editor.*` settings like files, also those for one language and those of the folder that the notebook is in. To have something else only in cells, put it into `notebook.editorOptionsCustomizations`. It comes before all other settings:

```json
"notebook.editorOptionsCustomizations": {
  "editor.fontSize": 14,
  "editor.wordWrap": "on"
}
```

As in VS Code, cells have some fixed values unless you change them there: the line with the cursor is marked only in the cell where you type, and the scroll bars have their usual size.

### Use the buttons without a mouse

The toolbar of a notebook is [one stop for **Tab**](window.md), and the arrow keys go from button to button. The next **Tab** goes to the list of cells. From there **Tab** goes to what belongs to the chosen cell, one after the other:

1. The buttons above the cell, such as **Run**, **Split Cell** and **Delete**. They are one stop as well. **Enter** presses a button and stays there, so that you can press it again. **Escape** goes back to the list, and so does any other key, which then works there.
2. The text of the cell, or the line that stands for a collapsed text. In a text, **Tab** types a tab. Press **Escape** to leave it.
3. The labels below the text that do something.
4. The buttons and links of its outputs, and the line that stands for hidden outputs or cells.
5. **+ Code** and **+ Markdown** below the cell. You see them while one has the keyboard.

**Tab** passes the other cells. Choose one in the list to get to its buttons. What gets the keyboard scrolls into sight.

The other commands are in the command palette under **Notebook**. Among them are running the cells above or below, joining cells, going to the cell that runs or that failed last, and collapsing all texts or outputs. **Change Cell Language** also has the key **Ctrl+K M**.

### The menu of a cell

Click **More Cell Actions** (…) at the right of a cell, or right-click its heading. With the keyboard, choose the cell in the list and press **Shift+F10** or the menu key. In the text of a cell, the menu is in the right-click menu under **Notebook Cell**.

It cuts, copies and pastes cells, inserts one above or below, joins it with the next ones, and changes it to Markdown or code. It also collapses its text or output, shows its line numbers and deletes it. Commands of extensions are in it too. An entry is gray while it cannot do anything, such as **Paste Cell** before you have copied one.

A Markdown cell with a heading has the button **Run Cells In Section**. It runs all cells up to the next heading of the same level.

Joining and splitting are one step to undo, from the list or from the text. Undo in the list does not take back typing or a change of the language.

Usually **Undo** in a text takes back what you typed in that cell. Turn off `notebook.undoRedoPerCell` to have one list of steps for the whole notebook. **Undo** then takes back the last change, in the list and in any text, also if it was typing in another cell.

## Find and replace

Press **Ctrl+F** (⌘F) to search all cells of a notebook. In the text of a cell, the box starts with the selected text or the word at the cursor. **Enter** and **F3** go to the next match, **Shift+Enter** and **Shift+F3** to the one before. **Escape** closes the box. **Up** and **Down** in the box bring back earlier searches.

The filter button chooses where to look:

| Filter | What it searches |
| --- | --- |
| **Markdown Source** | The text of Markdown cells as it is written |
| **Rendered Markdown** | Their formatted text |
| **Code Cell Source** | The text of code cells |
| **Code Cell Output** | Printed text, errors and Markdown in outputs |

If both kinds of Markdown are on, the app searches the one that a cell shows. A match in the source of a formatted cell opens the cell for editing until you close the box. Matches in a folded section unfold it. HTML, SVG and images in outputs are not searched, and neither are lines that a shortened output leaves out.

**Find in Selection** stays in the selected cells, or in the selected lines of one cell.

Press **Ctrl+H** (⌥⌘F) to replace. Only the source of cells can change, so **Replace** does nothing on a match in formatted text or an output. **Replace All** needs all matches to be in the source. Turn off the other filters for that. **Undo** in the list takes back all replacements at once.

The Search view also [looks into the cells](search.md#search-in-notebooks) of open notebooks.

## Cursors in several cells

This is an experiment, as in VS Code. Turn it on with `notebook.multiCursor.enabled`.

| Key | In the text of a cell |
| --- | --- |
| **Ctrl+D** (⌘D) | Select the word at the cursor, then the next place where it is. That can be in another cell. |
| **Ctrl+Shift+L** (⇧⌘L) | Select the word in all cells |
| **Escape** | Go back to one cursor |

Then type, delete, cut or paste, and move with the arrow keys. All these cells follow. Words must have the same upper and lower case. In the find box, **Ctrl+Shift+L** selects everything that the search found in the source of cells.

**Undo** goes back step by step as long as there are several cursors. A click, or leaving the cell, ends it too. After that, **Undo** takes back the edits in all cells at once.

## Headings and symbols

**Outline** in Explorer lists the headings of a notebook. Its filter button adds Markdown cells without a heading, cells with code, and the symbols in these cells if an extension provides them. Click an entry to show its cell. Double-click to go there with the keyboard as well.

Point at a heading to run all cells of its section, or to fold the section with the **…** button. Point at a cell with code to run it. While a cell runs, its icon changes. Errors and warnings color the entry of their cell and the headings above it, as [in files](explorer.md#outline).

The [breadcrumbs](breadcrumbs.md) show the headings above the selected cell, and the cell itself if it has code. Their lists have the same entries as **Outline**. While you choose one, the notebook scrolls to it. **Escape** goes back.

**Go to Symbol in Editor** (Ctrl+Shift+O, or ⌘⇧O on macOS) lists all cells and the symbols in code cells. Type to filter them.

**View: Toggle Notebook Sticky Scroll** keeps the headings of a section at the top while you scroll through its cells. Click a heading to go to it, or the arrow in front of it to fold the section. Right-click it to run the section.

The symbols of at most 50 code cells are shown.

## Languages in cells

Cells have the features of their language, like files. You see problems, colors, inlay hints, code lenses, links and brackets in every cell on the page. In the text of a cell, use the keys and the right-click menu that you know from files: suggestions, parameters, hovers, definitions, references, renaming, quick fixes and formatting. HTML names in two tags can change together. A box in front of a color opens the [color picker](colors.md).

- **Problems** lists each cell as its own file, such as **plan.ipynb • Cell 3**. Click a problem to go to its cell. F8 goes from one cell to the next too.
- A definition or a reference can lead to another cell, and a new name can change several cells. Undo takes a new name back in all of them. If other files changed too, it asks whether to take it back there as well.
- References and several definitions open [in a view below the line](definitions.md), as in files. The cell gets taller for it, and the page scrolls until you see all of it. F4 goes on to the next place, also in another cell. In the box of an interactive window or a REPL, you get a list instead.
- JavaScript, TypeScript, CSS, HTML and JSON work without an extension. Each cell stands alone for them: a name from another cell is unknown, and **Problems** has only mistakes in the syntax of JavaScript and TypeScript. Extensions for a notebook language can connect the cells.

Commands that move, sort, join or comment lines work in the text of a cell, and so does **Ctrl+D** to select the next occurrence.

## Paste and drop in cells

Pasting in a cell works as in a file. If an extension knows several ways to paste something, a button appears where you can [choose another way](copying.md#paste-in-another-way). In a Markdown cell, an address that you paste over selected words becomes a link.

Paste a picture into a Markdown cell of a Jupyter notebook to keep it in the notebook as an attachment. Set `ipynb.pasteImagesAsAttachments.enabled` to `false` to turn this off.

Hold **Shift** and drop a file into a cell to insert its path. In a Markdown cell, you get a link to the file, or the image. For an image, the button below the text also has **Insert Image as Attachment**. Without **Shift**, the file opens.

## Format cells

**Notebook: Format Notebook** formats the cells with the formatters that extensions have for their languages. Cells without a formatter stay as they are. All of it is one step to undo. **Format Cell** formats one cell. If several extensions can format a language, the app offers to choose one of them for `editor.defaultFormatter`. An extension can also format whole notebooks at once. Then `notebook.defaultFormatter` chooses between such extensions.

A save can change the cells first. It goes in this order:

1. `files.trimTrailingWhitespace` removes spaces and tabs at the ends of lines in code cells.
2. `notebook.codeActionsOnSave` runs code actions, such as `{"source.fixAll": "explicit", "notebook.source.organizeImports": "explicit"}`. Kinds that start with `notebook` run once for the notebook and can change all cells. Others run for each code cell and can only change that one.
3. `notebook.formatOnSave.enabled` formats the cells. `editor.formatOnSave` and `editor.codeActionsOnSave` do not count for cells.
4. `notebook.insertFinalNewline` and `files.trimFinalNewlines` fix the last line of code cells. `files.insertFinalNewline` does not count for cells.

After 8 seconds the notebook is saved without the rest. A formatter that fails does not stop a save. With `notebook.formatOnCellExecution`, a cell is formatted before it runs.

The app finds the indentation of a cell in its text, as it does for files. The status bar shows it for the selected cell. Click it to use tabs or spaces, to choose a size, or to convert all cells. The choice is kept in `notebook.editorOptionsCustomizations` and counts for all notebooks.

## Extensions that read keys

An extension with modes, such as Vim emulation, works in cells as it does in files. It reads the keys, moves the cursor, runs commands of the editor and can choose another cursor or other line numbers for a cell. **Escape** is for the extension first if it wants the key. Press it again to go back to the list of cells.

This is tested with a small extension of our own. See [extensions that read what you type](line-commands.md#extensions-that-read-what-you-type).

## Compare notebooks

A comparison of two versions of a notebook shows their cells side by side, for example when you click a changed notebook in Source Control. New cells are only at the right, removed cells only at the left. A cell that changed shows both texts with the changes marked.

- Each cell has the sections **Input**, **Metadata** and **Outputs**. The sections that changed are open. Click a heading to open or close one.
- Cells that did not change are hidden behind a line such as "3 hidden cells". Click its arrow or double-click the line to show them. **Show Unchanged Cells** and **Hide Unchanged Cells** in the toolbar do that for all.
- **Go To Cell** at the heading of a cell opens the notebook with this cell selected.
- The button at the heading of a changed section brings back that part from the left side. The notebook is not saved by it. **Undo** in the notebook takes that back.
- **Alt+F3** and **Shift+Alt+F3** go to the next and the previous change. The arrows in the toolbar do the same.
- **Tab** goes from the toolbar through the headings of the cells and sections and the lines for hidden cells. **Enter** opens or closes one. The arrow keys go from the heading of a section to its buttons.
- **More Actions…** in the toolbar hides changes of metadata or outputs. **Open Text Diff Editor** compares the text of the files, and **Show Cells** goes back.

**File: Compare Active File with Saved** shows the cells that you changed since the last save. The arrow of a cell takes back what you changed in it. **File: Compare Active File with Clipboard** compares the text of the notebook's file with copied text.

Outputs that are web pages are shown as text in a comparison, so nothing in them runs.

## Markdown cells

A Markdown cell shows its text formatted. Press **Enter** or double-click to edit it. **Escape** or **Ctrl+Enter** formats it again. Attachments of the cell and PNG and JPEG files in the folder of the notebook or in the workspace are shown. Images from the web and HTML are not.

A click on a link opens what it leads to. Markdown and HTML in outputs have the same links.

| Link | What opens |
|---|---|
| `[Results](#results)` | The heading "Results" in this notebook, at the top of the page. Names are in lower case, with `-` instead of blanks and without punctuation. A second heading with the same name is `#results-1`. |
| `[Here](#here)` | The place in a Markdown cell that has `<a id="here"></a>` |
| `[Notes](docs/notes.md)` | A file beside the notebook. A path with `/` at the start is a full path, and one with `~/` starts in your home folder. A folder shows in Explorer. |
| `[Line 12](notes.md#L12)` or `notes.md:12:5` | The file at a line, or at a line and a column. `#L3,1-L5,9` selects a part. |
| `[Page](https://example.com)` | The page in your browser, after a question. `mailto:` starts your mail program. |

Links to other programs and to most commands are plain text.

A heading starts a section, which goes on to the next heading of the same or a higher level. Click the arrow beside the heading to fold the section. It appears under the mouse and on the selected cell. Copying, cutting and moving treat a folded section as one. Deleting a folded heading keeps the cells below it. Folded sections and collapsed cells are not saved with the notebook.

## Settings

| Setting | Default | Meaning |
| --- | --- | --- |
| `notebook.lineNumbers` | `off` | Line numbers in cells. **Show Cell Line Numbers** changes one cell. They count from the cursor if `editor.lineNumbers` is `relative`. |
| `notebook.insertToolbarLocation` | `both` | Where the buttons that insert cells are: `betweenCells`, `notebookToolbar`, `both` or `hidden` |
| `notebook.globalToolbar` | `true` | The toolbar above the cells. Without it, its actions are in the **…** menu beside the tabs. |
| `notebook.globalToolbarShowLabel` | `always` | Names beside the icons in this toolbar: `always`, `never`, or with `dynamic` as many as there is room for |
| `notebook.experimental.insertToolbarAlignment` | `center` | Where the buttons between cells are. With `left` there is one button, for code. |
| `notebook.experimental.openGettingStarted` | `false` | Offer a walkthrough with layouts for notebooks |
| `notebook.cellToolbarLocation` | `{"default": "right"}` | Where the buttons of a cell are: `left`, `right` or `hidden`. A notebook type can have its own place. |
| `notebook.cellToolbarVisibility` | `click` | When a cell shows its buttons: only when it is selected, or with `hover` also under the mouse |
| `notebook.cellFocusIndicator` | `gutter` | Mark selected cells with a line at the left, or with a `border` around them |
| `notebook.compactView` | `true` | Less space at the left of code cells |
| `notebook.showFoldingControls` | `mouseover` | When to show the arrow of an open section: `mouseover`, `always` or `never`. With `never`, closed sections have none either. |
| `notebook.dragAndDropEnabled` | `true` | Move cells with the mouse |
| `notebook.cellExecutionTimeVerbosity` | `default` | `verbose` also shows when a run was |
| `notebook.consolidatedRunButton` | `false` | Put the commands that run the cells above or below in a menu beside **Run** |
| `notebook.navigation.allowNavigateToSurroundingCells` | `true` | **Up** and **Down** leave the text of a cell |
| `notebook.scrolling.revealNextCellOnExecute` | `fullCell` | How far **Shift+Enter** scrolls: `fullCell`, `firstLine` or `none` |
| `notebook.output.textLineLimit` | `30` | How many lines of a printed text to show |
| `notebook.output.scrolling` | `false` | Show outputs in an area of that height that scrolls |
| `notebook.output.wordWrap` | `false` | Wrap long lines of printed text |
| `notebook.output.linkifyFilePaths` | `true` | Make links of the paths of files in printed text |
| `notebook.output.minimalErrorRendering` | `false` | Only show the name and message of an error, with **Show Details** for the rest |
| `notebook.consolidatedOutputButton` | `true` | The **…** button beside an output |
| `notebook.displayOrder` | `[]` | Which form of an output to show if it has several, such as `["text/plain"]` |
| `notebook.confirmDeleteRunningCell` | `true` | Ask before a running cell is deleted |
| `notebook.undoRedoPerCell` | `true` | Each cell has its own steps to undo |
| `notebook.multiCursor.enabled` | `false` | [Cursors in several cells](#cursors-in-several-cells) |
| `notebook.cellFailureDiagnostics` | `true` | Mark the place where a cell failed, if its kernel tells it |
| `notebook.backup.sizeLimit` | `10000` | Interactive windows and REPLs come back after a restart. If their outputs have more than this many kilobytes together, they come back without them. `0` has no limit. |
| `notebook.find.filters` | all `true` | Where a search looks at first: `markupSource`, `markupPreview`, `codeSource` and `codeOutput` |
| `notebook.outline.showMarkdownHeadersOnly` | `true` | Leave out Markdown cells without a heading in **Outline** and in the lists of breadcrumbs |
| `notebook.outline.showCodeCells` | `false` | Show cells with code there |
| `notebook.outline.showCodeCellSymbols` | `true` | Show the symbols in these cells too |
| `notebook.breadcrumbs.showCodeCells` | `true` | Show the selected cell in the breadcrumbs if it has code |
| `notebook.gotoSymbols.showAllSymbols` | `true` | **Go to Symbol in Editor** offers the symbols in code cells, not only the cells |
| `notebook.stickyScroll.enabled` | `false` | Keep the headings of a section at the top |
| `notebook.stickyScroll.mode` | `indented` | Whether these headings are `indented` by their level or `flat` |
| `notebook.defaultFormatter` | `null` | The ID of the extension that formats whole notebooks, if several can |
| `notebook.formatOnSave.enabled` | `false` | Format the cells before a notebook is saved |
| `notebook.formatOnCellExecution` | `false` | Format a cell before it runs |
| `notebook.codeActionsOnSave` | `{}` | Code actions to run before a notebook is saved. `never` leaves out an action that others would include. |
| `notebook.diff.enablePreview` | `true` | Compare notebooks cell by cell. Otherwise, and with a screen reader, their text is compared. |
| `notebook.diff.overviewRuler` | `false` | Show a ruler beside the compared cells. It has a color for each change, and scrolls when you click or drag it. |
| `notebook.diff.ignoreMetadata` | `false` | Leave out changes of metadata when notebooks are compared |
| `notebook.diff.ignoreOutputs` | `false` | Leave out changes of outputs there |
| `notebook.diff.experimental.toggleInline` | `false` | Offer **Toggle Inline View**, which shows both versions of a cell in one column |
| `notebook.insertFinalNewline` | `false` | End the text of code cells with a line break when a notebook is saved |
| `notebook.editorOptionsCustomizations` | `{}` | [Settings for the editors in cells](#settings-for-the-editors-in-cells) |

A longer text shows its first and last lines, with links to scroll through all of it or to open it as a file.

## Interactive windows

An extension with a kernel can open an interactive window. The cells above show the code that ran, with its output. The box below them takes the code that runs next. Suggestions, colors and other language features work in the box as in a file. Its language is that of the kernel.

| Key | In the box |
| --- | --- |
| **Enter**, **Ctrl+Enter** (⌘Enter) | Run the code. It becomes the last cell, and the box is empty again. |
| **Shift+Enter** | Start a new line |
| **Up** at the start, **Down** at the end | Go through the code that ran before |
| **Ctrl+Up** (⌘↑ at the start) | Go to the cells |
| **Ctrl+Home**, **Ctrl+End** (⌘↑, ⌘↓) | Scroll to the first or the last cell |

With `interactiveWindow.executeWithShiftEnter`, **Shift+Enter** runs the code and **Enter** starts a new line. **Interactive Window: Focus Input Editor** in the command palette goes back to the box, also from another editor.

You can run more code while a cell is still running. The kernel decides what runs first. **■ Stop** in the toolbar interrupts it.

Code that ran can be selected, copied, collapsed and deleted, but not changed. **Undo** in the list brings a deleted cell back.

**Split Editor** gives the window one more editor, as for [other notebooks](#a-notebook-in-several-editors). Both show the same cells and the same text in the box, and **Up** goes through the same code. Each has its own cursor in the box and its own place in the list, so you can read an old output in one and run code in the other. The window stays open until its last editor closes.

The window closes without a question, and its cells are gone then. Set `interactiveWindow.promptToSaveOnClose` to be asked. **Save As…** makes a notebook of the cells. The end of the file name chooses the type of the notebook. After a restart of the editor or the extension host, the window opens again with its cells, their output and the text in the box, in all of its editors. The kernel starts from the beginning.

| Setting | Default | Meaning |
| --- | --- | --- |
| `interactiveWindow.executeWithShiftEnter` | `false` | Run the box with **Shift+Enter** instead of **Enter** |
| `interactiveWindow.showExecutionHint` | `true` | Show in the empty box which key runs it |
| `interactiveWindow.alwaysScrollOnNewCell` | `true` | Always scroll to the newest output. Otherwise the window only scrolls if you see its end. |
| `interactiveWindow.collapseCellInputCode` | `fromEditor` | Collapse the code of new cells: `always`, `never`, or only that of cells which an extension adds |
| `interactiveWindow.promptToSaveOnClose` | `false` | Ask before a window closes. It counts for windows that open later. |

## REPLs

An extension can show a notebook as a REPL, as the Python extension does for its native REPL. It looks and works like an interactive window: the cells above are what ran, and the box below them takes the code that runs next. The box is the last cell of the notebook. The language is that of this cell. It can have several editors, too.

The keys of the box are those of interactive windows, and `interactiveWindow.executeWithShiftEnter` counts here too. In the cells, **⌘↓** goes to the box on macOS. Two commands find the REPL that ran last from anywhere:

| Command | Key |
| --- | --- |
| **REPL: Focus Input Editor** | **Alt+Home** twice |
| **REPL: Focus Most Recent REPL Execution** | **Alt+End** twice |

A REPL without a file closes without a question, unless `interactiveWindow.promptToSaveOnClose` is on. It opens again after a restart, with its cells and the text in the box. A REPL of a file is saved like other notebooks, with the text in the box as its last cell. Next time the file opens as an ordinary notebook.

With a screen reader, the output is read when code has run, and the keyboard goes to the box when an extension runs code in a REPL that you see. See [Accessibility](accessibility.md) for the two settings.

## Variables

Many kernels tell which variables there are. **Notebook: Show Variables** lists those of the notebook in front.

With `notebook.variablesView`, they are also in **Run and Debug**, below the breakpoints. The view follows the cells that run. It shows the notebook that was in front last, and is empty when that closes. A REPL shows its variables there without the setting. Once the view is there, it stays until the next start, also if you turn the setting off. **Notebook: Show Variables** goes to the view then, and so does **Run and Debug: Focus on Notebook Variables View** from anywhere.

| Key | In the list |
| --- | --- |
| **Up**, **Down**, **Home**, **End** | Choose a variable |
| **Right**, **Left** | Open or close a variable with parts. **Left** also goes to the one that it is in. |
| **Enter**, **Space** | Open or close it |

Lists with more than 100 items come in parts. The menu of a variable has **Copy Value** and the commands that extensions add for it.

Cells can show values too. After a cell has run, `notebook.inlineValues` puts the values of its variables at the ends of the lines where they are used last. Variables in functions, classes, comments and texts are left out. If an extension knows the values for the language, those are shown instead. They go when the text of the cell changes, when its output is cleared, or with **Notebook: Clear All Inline Values**. Nothing is shown while a program is being debugged.

| Setting | Default | Meaning |
| --- | --- | --- |
| `notebook.variablesView` | `false` | Show the variables of notebooks in Run and Debug |
| `notebook.inlineValues` | `off` | Show values in cells after they ran. `on` always does, and `auto` only if an extension knows the values |

## Extension edits

Extensions can apply `NotebookEdit` operations to one or more open notebooks in a single `WorkspaceEdit`. They can insert, replace or remove cells and replace notebook or cell metadata. Cells outside the changed ranges keep their editors and individual undo histories. The workbench checks the full batch first. It rejects overlapping replacements, stale versions, edits to removed cells and changes during a save or execution. A confirmation prompt appears for edits marked `needsConfirmation`.

The host accepts up to 2,048 operations, 2,048 inserted cells and 16 MiB per batch. Save the notebook to write the edited cells, metadata and outputs to disk.

One edit can also change cells, texts and files, in the order that the extension gives them. If a part fails, the parts before it stay. **Undo** in one of the places takes back all of them, and asks first if texts in other files changed. New cells in several notebooks are one step without a question.

**Undo** also takes back metadata that an extension changed, as a step of its own. What an extension notes in a cell right after you made it or changed its language belongs to that change, such as the ID that a Jupyter notebook gives to each cell. The number of the last run stays, like the outputs.

An edit can rename the file of an open notebook, replace or delete it. A notebook with unsaved changes is not replaced or deleted.

## Extension renderers

A loaded extension can contribute a standalone `notebookRenderer` module for a MIME type. Its `activate` and `renderOutputItem` functions run in WKWebView on macOS or WebView2 on Windows. The extension receives output bytes and metadata. The workbench loads the renderer module from the extension directory and routes `createRendererMessaging` messages to live outputs in the requested notebook.

Renderers can extend a parent and call `getRenderer` to use another renderer’s API. Base modules activate before extenders. Optional extender errors go to Output. Each output has its own webview context, and removing the output releases its listeners and renderer state.

Static notebook preloads and scripts from the selected controller run before rendering. The host uses the capabilities they provide to match renderer dependencies. Controller scripts must be inside the controller extension. A single matching controller with preloads is associated automatically. With multiple matching controllers, run a cell and choose a controller.

Extensions on [another computer](remote.md) draw outputs in the same way. Their scripts stay over there. The page of an output asks for each file when it needs it, and it only gets files from the folders of the extensions that may draw the output.

Each notebook can display up to eight webview outputs at once. A custom item and its metadata must fit in 8 MiB. Larger or unsupported outputs fall back to a native preview.

Changing the loaded extensions restarts the host. Open notebooks come back with their unsaved changes, but their cells have to finish first. A new notebook without any change has to be closed or saved.
