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

**Duplicate Selection** selects the new copy. With an empty cursor it copies the current line down. **Join Lines** removes indentation at the join. **Copy Line** copies a line once, also with several cursors in it. **Transpose Characters around the Cursor** swaps neighboring grapheme clusters, including an adjacent newline at the end of a line.

**Sort Lines Ascending**, **Sort Lines Descending**, **Reverse Lines** and **Delete Duplicate Lines** operate on the whole document for one single-line selection. For a multiline selection, end at column one to leave the last row outside the operation. The final newline is preserved. Sorting puts `a` before `B` and `é` next to `e`, as VS Code does in English. Duplicate detection uses exact text and retains the first occurrence.

**Insert Line Above** and **Below** indent the new line like Enter does. A moved line takes the indentation of the block it lands in when `editor.autoIndent` is `full`, the default.

Search for **Transform to** to change a selection or the word at each empty cursor. The choices are uppercase, lowercase, title, snake, kebab, camel and Pascal case. The characters of `editor.wordSeparators` end a word.

## When something else changes the file

Formatters, extensions, suggestions, renames and other programs can change a file while you work in it. Every cursor and selection then stays with its text, and code you have folded stays folded.

- Formatting keeps the line with the cursor at the same height on the screen. **Format Document** scrolls to the cursor if it was out of view.
- A suggestion that also adds an import leaves your line where it is.
- Other panes and separate windows with the same file keep showing the same lines.
- If a formatter returns the whole file, only the parts that differ count as changed.
- Undo brings back every cursor and selection from before the change. Redo puts them where they were after it.

A cursor in replaced text keeps its distance from the start of that text, but does not leave it.

## Indentation and brackets

Enter, typed closing brackets, moved lines and **Reindent Lines** use the rules in each language's configuration. The app includes those of the 65 languages that VS Code ships and of plain text, so they work without an extension host. An extension's `language-configuration.json` or `languages.setLanguageConfiguration` call replaces them key by key.

| `editor.autoIndent` | What decides the indentation |
| --- | --- |
| `full` | Indentation patterns, Enter rules and brackets |
| `advanced` | Enter rules and brackets |
| `brackets` | Brackets |
| `keep` | The line above |
| `none` | Nothing |

Many languages, Python among them, only have Enter rules. **Reindent Lines** changes nothing where a language has no indentation patterns.

**Tab** adds space up to the next tab stop. On a blank line it goes to the indentation of the block first. With several lines selected it indents them, except blank ones. **Shift+Tab** moves the lines back to the previous tab stop, wherever the cursor is.

Enter, Tab and **Insert Line Below** can leave a line with nothing but indentation. The next edit elsewhere empties that line. One Undo takes back both.

Type an opening bracket, a quote or the start of a comment to add its other half at every cursor. Type the closing character to move over it, or press Backspace between the two to delete both. The editor remembers which ones it added until your cursor leaves them.

Backspace takes one part from a letter that has several, such as a vowel in Thai, and the last person from an emoji of a family. Delete removes all of it.

| Setting | Values | Effect |
| --- | --- | --- |
| `editor.autoClosingBrackets`, `editor.autoClosingQuotes`, `editor.autoClosingComments` | `languageDefined`, `beforeWhitespace`, `always`, `never` | When typing one half of a pair adds the other |
| `editor.autoClosingOvertype` | `auto`, `always`, `never` | Whether a typed closing character moves over the same one. `auto` does so for those the editor added |
| `editor.autoClosingDelete` | `auto`, `always`, `never` | Whether Backspace and **Delete Word Left** delete both halves |
| `editor.autoSurround` | `languageDefined`, `quotes`, `brackets`, `never` | Which characters go around a selection |
| `editor.useTabStops` | `true`, `false` | Whether Backspace, Shift+Tab and Tab on selected lines go to the next tab stop. With `false`, lines move by a whole step and Backspace removes one character |
| `editor.stickyTabStops` | `false`, `true` | Whether Left, Right and the mouse treat the spaces at the start of a line as tabs |
| `editor.tabFocusMode` | `false`, `true` | Whether Tab [moves the focus](window.md#let-tab-move-the-focus) instead of indenting |
| `editor.trimAutoWhitespace` | `true`, `false` | Whether a line loses the indentation the editor added if you type nothing there |
| `editor.trimWhitespaceOnDelete` | `false`, `true` | Whether Delete at the end of a line also removes the indentation of the next line |

All cursors get the other half, or none of them does. In front of a word or in a string, you see only what you type. These rules also cover untitled files, separate windows and notebook cells.

Undo takes back typed text word by word, each with the space in front of it.

This differs from VS Code in two ways.

- When a typed character changes the indentation or surrounds a selection, the first Undo restores the text around it and the second removes the character.
- Scripts and styles inside HTML follow the HTML rules.

A closing bracket is not added if one [without a partner](brackets.md) already follows. Pasted lines keep their indentation unless you turn on `editor.autoIndentOnPaste`. The [guide to copy and paste](copying.md#indent-pasted-code) explains it.

## Names that change together

The names in an opening tag and its closing tag belong together. Turn on `editor.linkedEditing`, and typing in one of them changes the other too. This works in HTML, JSX and TSX files, and in other languages if an extension supports it.

A tint marks both names while the cursor is in one of them. One Undo takes back what you typed in both. Suggestions and input methods change both names too.

The names stay linked until the cursor leaves them, or you type something that can't be part of a name, such as a space. Press Escape to stop earlier.

To link names only once, leave the setting off, put the cursor in a name and run **Start Linked Editing**, Ctrl+Shift+F2 or ⇧⌘F2 on macOS.

You need a single cursor. Separate windows don't link names yet. Themes set the tint with `editor.linkedEditingBackground`.

## Cursors and selections

| Command | macOS | Windows |
| --- | --- | --- |
| Cursor Undo | Cmd+U | Ctrl+U |
| Expand Line Selection | Cmd+L | Ctrl+L |
| Set Selection Anchor | Cmd+K Cmd+B | Ctrl+K Ctrl+B |
| Select from Anchor to Cursor | Cmd+K Cmd+K | Ctrl+K Ctrl+K |
| Move Last Selection to Next Find Match | Cmd+K Cmd+D | Ctrl+K Ctrl+D |
| Change All Occurrences | Cmd+F2 | Ctrl+F2 |
| Replace with Previous / Next Value | Shift+Cmd+, / . | Ctrl+Shift+, / . |

An input method, such as one for Chinese or Japanese, types at every cursor and in linked fields of a snippet. You see the word at one of them until it is finished. One Undo takes it back everywhere. If you stop before that, the text you had selected is back.

Press Shift+F10 or the Menu key, or run **Show Editor Context Menu**, to open the menu of a right click at the cursor. If the cursor is out of sight, the text scrolls to it first. Nothing opens with `editor.contextmenu` set to `false`. The keys also work in a comparison, in the text of a notebook cell and in an editor window. In a terminal, only the Menu key opens the menu, because Shift+F10 belongs to the program that runs there.

Each split keeps its own list of up to 50 earlier cursor positions, and the scroll position that went with each one. **Cursor Redo** steps forward again. An edit clears neither the list nor the selection anchor, which moves with the text around it.

**Delete Word** removes the word around the cursor. **Move Selected Text Left** and **Right** shift a selection by one character within its line. **Transpose Letters** swaps the two characters around the cursor. **Insert Final New Line** adds a line ending if the file lacks one. Replacing with the next value changes a number or steps through pairs such as `true` and `false`.

Run **Add Cursors to Bottom** or **Top** for a cursor on every line in that direction. Use Shift+Alt with Ctrl or Cmd and an arrow key to select a column. In [Column Selection Mode](selecting.md#select-columns), Shift and an arrow key are enough.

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

Extensions can also send text and scroll. These names have no prefix. The ones that type, paste, cut, undo or redo also accept `default:` in front.

- `type`, `paste`, `replacePreviousChar` and `compositionType` insert text at every cursor. Typing `(` closes the bracket and opens suggestions as a key press does. `paste` also takes `multicursorText`, `pasteOnNewLine` and `isBlock` for a [column](copying.md#paste-columns).
- `editor.action.reindentlines` and `editor.action.reindentselectedlines` indent existing lines again.
- `undo`, `redo`, `cut`, `deleteLeft`, `deleteRight`, `lineBreakInsert` and the `deleteWord…` family edit the text.
- `cursorUndo`, `cursorRedo`, `cursorColumnSelect…`, `setSelection` and `expandLineSelection` change the selection.
- `createCursor`, `lastCursorWordSelect` and `columnSelect` do what the mouse does: a click with Alt, a double-click with Alt, and a drag with the middle button. They need the arguments that VS Code gives them, such as `position` with `lineNumber` and `column`, which start at one.
- `editorScroll`, `revealLine` and the `scroll…` family move the view. As in VS Code, `lineNumber` starts at zero.

```js
await vscode.commands.executeCommand('type', { text: 'hello' })
await vscode.commands.executeCommand('editorScroll', { to: 'down', by: 'halfPage', revealCursor: true })
await vscode.commands.executeCommand('revealLine', { lineNumber: 119, at: 'top' })
```

## Extensions that read what you type

An extension can register `type`, `replacePreviousChar`, `compositionType`, `compositionStart`, `compositionEnd`, `paste` or `cut` itself, as Vim extensions do. Keys, input methods and Enter then go to the extension instead of the editor. It calls the same name with `default:` in front to insert the text.

```js
vscode.commands.registerCommand('type', args => {
  if (insertMode) return vscode.commands.executeCommand('default:type', args)
  return runNormalModeKey(args.text)
})
```

- An extension with the activation event `onCommand:type` starts on the first key and receives it.
- Keys arrive in order, and the next one does not wait for the extension to finish. Commands that change the editor run one after another, each on the text left by the one before.
- With a selection or several cursors, unfinished input method text is not shown. The extension receives the finished text.
- Set `editor.options.cursorStyle` to show a block, underline or outline cursor. This works in files, untitled documents and documents from a provider.
- Extensions only see the main window. Typing in a separate window goes straight to its editor.

This is tested with a small modal editing extension. No published Vim extension has been tried yet.

## Verification

Run `cargo test --locked --offline -- line_commands auto_indent typing` from the project root. After building the extension host, run `node --test test/multi-cursor.test.mjs test/language-rules.test.mjs test/typing.test.mjs` from `host/`. The desktop probe uses a disposable workspace and a test extension.

```sh
CODE_GPUI_LINE_COMMANDS_PROBE=1 cargo run --features smoke -- --smoke-test
CODE_GPUI_EDITOR_COMMANDS_PROBE=1 cargo run --features smoke -- --smoke-test
CODE_GPUI_AUTO_INDENT_PROBE=1 cargo run --features smoke -- --smoke-test
CODE_GPUI_TYPING_PROBE=1 cargo run --features smoke -- --smoke-test
CODE_GPUI_PAIRS_PROBE=1 cargo run --features smoke -- --smoke-test
```
