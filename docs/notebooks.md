# Native notebooks

The [Text Notebook extension](../examples/notebook-extension) contributes a `.gpnb` serializer and an uppercase text controller using the public VS Code APIs. Its controller transforms text without evaluating it.

Build the host first, then open a scratch copy.

```sh
scratch=$(mktemp -d)
cp examples/notebook-extension/hello.gpnb "$scratch/notes.gpnb"
cargo run --locked -- "$scratch" "$scratch/notes.gpnb" --extension examples/notebook-extension
```

1. Run **Notebook: Reopen Active File as Notebook** in the command palette. For a binary format, use **Notebook: Open Notebook…** instead of opening it as text.
2. Edit the code cell and press **Shift+Enter** or click **Run**. If more than one compatible controller is available, select a kernel. **Stop** forwards cancellation to the controller.
3. Use **+ Code** or **+ Markdown** to insert a cell below the current cell. **Delete** removes a cell. **⌘S** saves through the extension serializer. The editor checks for external modifications before replacing the file.
4. Choose **File → Save As…** and give the copy a new name matching the same notebook type, such as `results.gpnb`. The copy takes the original tab’s place and keeps the selected cell ranges. Subsequent saves update the copy. The original file remains unchanged.

To start from scratch, run **Notebook: New Notebook…**. If several notebook types are available, pick one. Add a cell and save to choose a destination. Cancelling the dialog leaves the draft open. Extensions can create a draft with `workspace.openNotebookDocument(type, data)` or omit the data for an empty notebook.

Finish running cells before using Save As. Choose an existing folder on a filesystem that supports hard links. This lets the host publish the complete file without overwriting a destination created while the serializer was running. If the notebook changes while saving, the original stays open.

Only run code with a kernel and workspace you trust. The app does not execute cells when you open a notebook.

## Coverage

GPUI owns the tab, cell editors, selection and output previews. Code - OSS supplies notebook documents, cell text documents, change events, serializers, kernel associations and execution events. Native edits go to the host in order. A late save response cannot clear new edits. The host retains metadata and binary output items for serialization and respects transient fields.

This implementation handles local files up to 16 MiB, using the first matching contributed filename selector. Previews show plain text, streams, error and JSON output up to 64 KiB per cell. The first 32 outputs per cell can show a static PNG or JPEG (up to 1 MiB and 2,097,152 pixels per image) or styled Markdown (up to 16 KiB). Preview decoding runs off the UI thread and shares a pixel budget across the notebook. The editor falls back to text or a MIME placeholder when no supported representation fits. Native previews do not execute scripts or fetch remote images. Markdown cells are editable source.

## Editor groups

Extensions can inspect a local notebook with `workspace.openNotebookDocument` without opening a tab. Calling `window.showNotebookDocument` opens or moves the notebook in a chosen editor group and can leave focus in the original editor. Extensions receive the visible notebooks across groups and the active notebook in the focused group. Each notebook has one native editor. The first selection determines the active cell, and `revealRange` scrolls to the start of the requested range.

## Toolbar actions

The active notebook shows extension commands from `notebook/toolbar`. Navigation actions appear after the cell controls and status actions sit at the right edge. Open **More Notebook Actions** (…) for secondary commands or actions that do not fit. Hover over an icon for its label.

Extensions can use conditions such as `notebookType == gpui.text-notebook`, `notebookCellType == code`, `notebookKernelSelected` and `!notebookHasRunningCell`. The command receives a context object with `ui: true`, `source: 'notebookToolbar'` and the active notebook’s URI in `notebookEditor.notebookUri`. The host checks the active notebook and command availability again after extension activation.

Each cell heading can show its own extension actions from `notebook/cell/title`. Groups starting with `inline` appear before **Delete**. Open **More Cell Actions** (…) to see secondary commands and actions that do not fit. Clicking a cell action keeps the current selection and passes that row’s original `NotebookCell` to the extension.

The host evaluates cell conditions separately for each row, including the cell type, language, focus, execution state and outputs. Rows with the same actions share a menu. The host discards stale clicks if the row moves, the notebook changes or the command becomes unavailable.

## Cell status bars

Extensions can register a `notebooks.registerNotebookCellStatusBarItemProvider` for a notebook type or `*`. Its items appear below the cell editor, with higher priorities nearer the left or right edge. Hover for a tooltip or click to run a command. Commands without arguments receive the original `NotebookCell`. Explicit arguments stay in the extension host.

GPUI reports the cells on screen through `NotebookEditor.visibleRanges` and `window.onDidChangeNotebookEditorVisibleRanges`. The host refreshes visible items on cell changes and provider events, cancels outstanding requests as cells leave the viewport and releases cached actions when the provider or notebook closes.

Set `notebook.showCellStatusBar` to `visible` (default), `hidden` or `visibleAfterExecute`. The last option shows status items during execution and after a recorded success or failure.

## Select and run cells

Click a cell heading to select it. Shift-click another heading to extend the selection. Use ⌘-click on macOS or Ctrl-click on Windows to toggle individual cells. Combine the modifier with Shift to add a range. **Select All** selects the entire notebook.

Press **Shift+Enter** or click **Run Selected** to send the selected code cells to one compatible kernel, once each in document order. Markdown cells are skipped. **Stop Selected** forwards cancellation for running cells in the selection. **Delete Selected** removes all selected cells, including Markdown cells. Finish composing text and stop running cells before deleting them.

Extensions can use `NotebookEditor.selections` and `window.onDidChangeNotebookEditorSelection` with multiple ranges. End indexes are exclusive. Inserting or removing other cells keeps surviving selected cells selected, even when that splits a range.

## Extension edits

Extensions can apply `NotebookEdit` operations to one or more open notebooks in a single `WorkspaceEdit`. They can insert, replace or remove cells and replace notebook or cell metadata. Cells outside the changed ranges keep their editors and individual undo histories. The workbench checks the full batch first. It rejects overlapping replacements, stale versions, edits to removed cells and changes during a save or execution. A confirmation prompt appears for edits marked `needsConfirmation`.

The host accepts up to 2,048 operations, 2,048 inserted cells and 16 MiB per batch. Save the notebook to write the edited cells, metadata and outputs to disk. Mixed text and notebook transactions and undo of a whole batch are still unsupported.

## Extension renderers

A loaded extension can contribute a standalone `notebookRenderer` module for a MIME type. Its `activate` and `renderOutputItem` functions run in WKWebView on macOS or WebView2 on Windows. The extension receives output bytes and metadata. The workbench loads the renderer module from the extension directory and routes `createRendererMessaging` messages to live outputs in the requested notebook.

Renderers can extend a parent and call `getRenderer` to use another renderer’s API. Base modules activate before extenders. Optional extender errors go to Output. Each output has its own webview context, and removing the output releases its listeners and renderer state.

Static notebook preloads and scripts from the selected controller run before rendering. The host uses the capabilities they provide to match renderer dependencies. Controller scripts must be inside the controller extension. A single matching controller with preloads is associated automatically. With multiple matching controllers, run a cell and choose a controller.

Each notebook can display up to eight webview outputs at once. A custom item and its metadata must fit in 1 MiB. Larger or unsupported outputs fall back to a native preview.

Full Jupyter compatibility remains in progress. Close notebook tabs before changing loaded extensions, since that restarts the host.
