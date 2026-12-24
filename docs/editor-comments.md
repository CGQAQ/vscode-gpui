# Comment commands

Press **Cmd+/** on macOS or **Ctrl+/** on Windows and Linux to toggle a line comment. For a few words inside a line, select them and choose **Edit → Toggle Block Comment**. Both commands work at multiple cursors and each command creates a single undo step.

| Command | macOS | Windows | Linux | VS Code command ID |
| --- | --- | --- | --- | --- |
| Toggle Line Comment | Cmd+/ | Ctrl+/ | Ctrl+/ | `editor.action.commentLine` |
| Add Line Comment | Cmd+K Cmd+C | Ctrl+K Ctrl+C | Ctrl+K Ctrl+C | `editor.action.addCommentLine` |
| Remove Line Comment | Cmd+K Cmd+U | Ctrl+K Ctrl+U | Ctrl+K Ctrl+U | `editor.action.removeCommentLine` |
| Toggle Block Comment | Shift+Option+A | Shift+Alt+A | Ctrl+Shift+A | `editor.action.blockComment` |

All four commands are available in the Command Palette, in `keybindings.json` and through `vscode.commands.executeCommand`. They work on editable local documents and writable provider tabs.

## Line comments

A selection ending in column one excludes that final row. The editor aligns prefixes at the shallowest complete indentation level in each selection. Multiple cursors on the same row change it once.

- **Toggle** removes a prefix when every nonblank line in the selection already has one. Otherwise it adds a prefix to each applicable line.
- **Add** can put another prefix in front of an existing one.
- **Remove** leaves unmarked lines alone.

After **Toggle Block Comment** has removed a comment, its text is selected.

Two settings default to true. Disable `editor.comments.insertSpace` to omit the space after the prefix or inside block delimiters. Disable `editor.comments.ignoreEmptyLines` to include blank lines in a selection. Toggling on a blank line still creates a comment ready for typing. Language overrides work in user and workspace settings.

```json
{
  "[python]": {
    "editor.comments.insertSpace": false
  }
}
```

## Language support

The editor looks up delimiters by the active document language. Rust and JavaScript use `//` and `/* */`. HTML and CSS support only blocks, so their line commands wrap whole lines. Plain text has no built-in comment delimiters. Scripts and styles in HTML and code blocks in Markdown have the comments of their own language. Between the tags of JSX, the commands use `{/* */}`.

Extensions can declare a JSONC configuration file in `contributes.languages[].configuration`. The editor recognizes `comments.lineComment` as a string or an object such as `{ "comment": "#", "noIndent": true }`, and `comments.blockComment` as a pair of strings. The configuration file must be a regular file beneath the extension root.

Runtime registrations from `vscode.languages.setLanguageConfiguration` override the declared comment syntax until disposed. The most recent registration providing comments wins. Local editor snippets use the same rules for `LINE_COMMENT`, `BLOCK_COMMENT_START` and `BLOCK_COMMENT_END`.

## Verification

Run `cargo test --locked --offline -- line_commands` from the project root. From `host/` run `npm run build` and `node --test test/comments.test.mjs`. The desktop probe uses a disposable workspace and a real test extension.

```sh
CODE_GPUI_COMMENTS_PROBE=1 cargo run --features smoke -- --smoke-test
```
