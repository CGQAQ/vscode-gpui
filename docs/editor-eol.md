# Line endings

Click **LF** or **CRLF** in the status bar of an editable text file, or run **Change End of Line Sequence** from the Command Palette. Pick LF or CRLF, or press Escape to cancel. The current choice is marked. This works for local files and writable file system providers.

A conversion keeps the caret, selections and scroll position. The document becomes dirty when its text or ending differs from the saved version. Save, Auto Save and Save As write the chosen sequence. Local files retain their encoding and byte order mark. Changes on disk are checked against the original bytes, including changes to line endings alone. Reload uses the sequence on disk. Local session drafts remember the pending choice.

The sequence that most lines of a file have is chosen when it opens. If a file has both, saving a change writes the chosen one in every line. A single carriage return, as in very old files, is a line break too. For a new or newline-free local file, set `files.eol` to `"\n"`, `"\r\n"` or `"auto"`. Auto uses CRLF on Windows and LF elsewhere. Language-specific overrides apply. A file without any line breaks has no on-disk evidence of the choice. It stays selected while open, and a fresh open uses the configured default.

The native editor keeps LF internally. Undo and Redo in the focused editor include conversions, also when an extension changes text and endings together. The editor owns the text history. A per-document history tracks conversions across up to 512 recent changes and resets on reload.

## Extensions

`workbench.action.editor.changeEOL` opens the same picker and waits for selection or dismissal. To set the ending programmatically, use the VS Code API.

```js
await editor.edit(edit => edit.setEndOfLine(vscode.EndOfLine.CRLF))

const edits = new vscode.WorkspaceEdit()
edits.set(editor.document.uri, [vscode.TextEdit.setEndOfLine(vscode.EndOfLine.LF)])
await vscode.workspace.applyEdit(edits)
```

`TextDocument.eol`, `getText()`, UTF-16 offsets and change events reflect the working sequence. An ending change produces a whole-document replacement event even when the document has no newline.

## Verification

Build the extension host with `npm run build --prefix host`. Run `node --test host/test/editor-eol.test.mjs` and `cargo test --locked --offline -- eol`. The desktop probe uses `CODE_GPUI_EOL_PROBE=1 cargo run --features smoke -- --smoke-test`.
