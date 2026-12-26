# Checklist and hex custom editors

Run the following commands from the repository root after building the extension host.

```sh
cargo run -- . examples/custom-editors/demo.checklist --extension examples/custom-editors
```

The native workbench matches the `*.checklist` selector. Click a checkbox to apply a `vscode.WorkspaceEdit` to the same document as the text editor. Try undo, redo and save with **Ctrl+Z**, **Ctrl+Y** and **Ctrl+S** on Windows or **⌘Z**, **⇧⌘Z** and **⌘S** on macOS.

Choose **Reopen Editor With… → Text Editor** from the Command Palette to see the source or add a new `- [ ]` line. Unsaved changes and undo history survive the switch. In Markdown files, choose **Checklist** from **Reopen Editor With…** or run **Custom Editor: Open Current File as Checklist** to exercise `vscode.openWith`.

To try the binary provider, create a disposable four-byte file.

```sh
mkdir -p target
printf '\000\001\376\377' > target/demo.bytegrid
cargo run -- . target/demo.bytegrid --extension examples/custom-editors
```

In PowerShell, use these commands instead.

```powershell
[System.IO.Directory]::CreateDirectory("$PWD/target")
[System.IO.File]::WriteAllBytes("$PWD/target/demo.bytegrid", [byte[]](0, 1, 254, 255))
cargo run -- . target/demo.bytegrid --extension examples/custom-editors
```

Enter a two-digit hexadecimal value, press Enter, then undo, redo and save. The extension owns the byte array, history callbacks and disk writes. This example reads the whole file into memory and displays 256 bytes per page. The page keeps its place in the file with `setState`, so it is there again after a restart. Use small test files. The sample does not watch for external edits.

To try recovery, change a byte in a trusted workspace. Wait for the backup, close the window and choose **Keep and Close**. Reopen the folder with the same extension. The restored editor has unsaved bytes. Save to write them to the original file, or discard to keep the disk version.

## Verification

```sh
npm run build --prefix host
npm test --prefix host
CODE_GPUI_DATA_DIR="$PWD/target/smoke/data" cargo run --locked --features smoke -- --smoke-test
```

The host tests launch the actual Code - OSS extension host with the example. The macOS smoke test above loads the HTML, CSS and scripts in WKWebView. To run the WebView2 checks on Windows, build the host and use PowerShell.

```powershell
$env:CODE_GPUI_SPLIT_PROBE = '1'
cargo run --locked --features smoke -- --smoke-test
Remove-Item Env:CODE_GPUI_SPLIT_PROBE
```

On both platforms, a command triggers the same DOM event handlers as a user edit. The test exercises the native keyboard bindings, checks saved bytes, switches editors through the picker and closes both tabs.

## Current scope

Each local path has one editor. The standard VS Code registration entry point is `window.registerCustomEditorProvider`. Text providers implement `resolveCustomTextEditor`. Binary or read-only providers implement `openCustomDocument` and `resolveCustomEditor`. Filename patterns, default and optional priorities, explicit opens and the editor picker are supported. Conditional contributions, per-workspace associations and split editors are outside this implementation. With `"priority": { "textEditor": "default", "diffEditor": "default" }` an editor also shows both sides of a comparison. Text Save As reopens the new path in the text editor. In the hex editor, **Save As…** writes the edited bytes through `saveCustomDocumentAs` and opens the copy in the hex editor. The original file stays unchanged. The hex provider writes to the supplied backup destination and reads from `backupId` on restore. A crash can lose edits since the last successful backup.
