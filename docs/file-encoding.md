# File encoding

Click the encoding in the status bar or run **Change File Encoding** in the Command Palette.

- **Reopen with Encoding** reads the file again using the selected decoder. Use this if text looks garbled. Save your edits first. If the file cannot be decoded, the editor keeps the previous buffer.
- **Save with Encoding** converts the current text through the normal save process, including extension save hooks. An untitled editor prompts for a destination. Choosing UTF-8 with BOM adds a byte order mark. Choosing UTF-8 removes it.
- **File: Open File with Encoding…** lets you choose a decoder before opening a file. This works even when a regular open fails.

The picker searches both display names and identifiers such as `windows1252` and `shiftjis`. **Auto Detect** checks for a Unicode byte order mark and otherwise tries UTF-8. It does not guess a legacy character set.

## Defaults and persistence

**Files · Encoding** in Settings controls new files and local text files opened without a Unicode signature. For example, to read a project's Japanese text files as Shift JIS, use this workspace setting.

```json
{
  "[plaintext]": { "files.encoding": "shiftjis" }
}
```

An explicit decoder takes priority over automatic detection. For UTF-8, opening preserves the actual presence or absence of a BOM. An existing UTF-16 file without a BOM keeps that format on ordinary saves. Explicitly saving as UTF-16 LE or BE writes a BOM. Encoding-only conversions preserve mixed line endings. To convert line endings too, use the [LF or CRLF control](editor-eol.md).

A save checks that the new bytes represent the text exactly and that the original file still matches the saved snapshot. A failed conversion leaves the file untouched. Recovery stores a pending output choice separately from the original encoding so it can still detect external changes.

## Extension support and scope

Local `workspace.openTextDocument(uri, { encoding: 'windows1252' })` calls can load a new document in the background or reopen a clean one. The host updates `TextDocument.encoding` and change listeners. Unknown identifiers fall back to normal opening. Extensions can invoke `workbench.action.editor.changeEncoding` to show the picker.

The [codec list](../src/document/encoding.rs) covers 37 choices. Legacy conversions must round-trip exactly. A noncanonical byte sequence can be rejected even if another decoder would show text for it. Local files are limited to 16 MiB on disk and after decoding to UTF-8. Both virtual provider documents and closed-file workspace edits retain their existing Unicode handling. Open a legacy file with the intended encoding before editing it through an extension.

## Verification

Build the extension host with `npm run build --prefix host`. Run `node --test host/test/encoding.test.mjs`, `cargo test --locked --offline -- encoding` and `CODE_GPUI_ENCODING_PROBE=1 cargo run --features smoke -- --smoke-test`.
