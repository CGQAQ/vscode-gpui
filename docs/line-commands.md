# Line and text commands

Use the Command Palette while editing a file. The **Selection** menu also offers Move Line, Copy Line and Duplicate Selection. With multiple cursors, a command edits all targeted ranges in one undo step. The active selection stays first. Edits follow the file's normal save and auto-save behavior.

| Command | macOS | Windows and Linux |
| --- | --- | --- |
| Move Line Up / Down | Option+↑ / ↓ | Alt+↑ / ↓ |
| Copy Line Up / Down | Shift+Option+↑ / ↓ | Shift+Alt+↑ / ↓ on Windows, Ctrl+Shift+Alt+↑ / ↓ on Linux |
| Delete Line | Cmd+Shift+K | Ctrl+Shift+K |
| Insert Line Above | Cmd+Shift+Enter | Ctrl+Shift+Enter |
| Insert Line Below | Cmd+Enter | Ctrl+Enter |
| Join Lines | Ctrl+J | Command Palette |
| Trim Trailing Whitespace | Cmd+K Cmd+X | Ctrl+K Ctrl+X |

**Duplicate Selection** selects the new copy. With an empty cursor it copies the current line down. **Join Lines** removes indentation at the join. **Transpose Characters around the Cursor** swaps neighboring grapheme clusters, including an adjacent newline at the end of a line.

**Sort Lines Ascending**, **Sort Lines Descending**, **Reverse Lines** and **Delete Duplicate Lines** operate on the whole document for one single-line selection. For a multiline selection, end at column one to leave the last row outside the operation. The final newline is preserved. Sorting uses a stable Unicode lowercase key and can differ from locale-specific sorting. Duplicate detection uses exact text and retains the first occurrence.

Search for **Transform to** to change a selection or the identifier at each empty cursor. The choices are uppercase, lowercase, title, snake, kebab, camel and Pascal case. Identifier detection uses the same letters, numbers, underscore and dollar sign as Add Next Occurrence. New lines inherit the source line's leading whitespace. Moving lines keeps their existing indentation.

## Extension commands

Use the same IDs in `keybindings.json` and `vscode.commands.executeCommand`. The following names take the `editor.action.` prefix.

- `moveLinesUpAction`, `moveLinesDownAction`, `copyLinesUpAction`, `copyLinesDownAction` and `duplicateSelection`
- `insertLineBefore`, `insertLineAfter`, `deleteLines`, `joinLines`, `transpose` and `trimTrailingWhitespace`
- `sortLinesAscending`, `sortLinesDescending`, `reverseLines` and `removeDuplicateLines`
- `transformToUppercase`, `transformToLowercase`, `transformToTitlecase`, `transformToSnakecase`, `transformToKebabcase`, `transformToCamelcase` and `transformToPascalcase`

The two additional command IDs are `deleteAllLeft` and `deleteAllRight`. Both omit the prefix.

```js
await vscode.commands.executeCommand('editor.action.transformToUppercase')
await vscode.commands.executeCommand('editor.action.trimTrailingWhitespace', { reason: 'auto-save' })
```

The second call preserves trailing whitespace through each active cursor. Trimming targets spaces and tabs across the buffer, including string literals. The host checks the active file or provider model and version before editing, then publishes the resulting document and UTF-16 selections before resolving the request. Read-only editors and active IME compositions reject edits.

## Verification

Run `cargo test --locked --offline -- line_commands` from the project root. After building the extension host, run `node --test test/multi-cursor.test.mjs` from `host/`. The desktop probe uses a disposable workspace and a test extension.

```sh
CODE_GPUI_LINE_COMMANDS_PROBE=1 cargo run --features smoke -- --smoke-test
```
