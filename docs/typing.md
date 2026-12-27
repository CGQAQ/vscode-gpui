# Indentation and overtype

## Choose spaces or tabs

A file that you open keeps the indentation that it has. The status bar shows it, for example **Spaces: 4**. Click it for these actions:

| Action | What it does |
| --- | --- |
| **Indent Using Spaces**, **Indent Using Tabs** | Sets what Tab writes in this file, and how wide a step is |
| **Change Tab Display Size** | Only changes how wide a tab looks |
| **Detect Indentation from Content** | Looks at the text again |
| **Convert Indentation to Spaces**, **Convert Indentation to Tabs** | Changes the start of every line. Undo takes it back |

New files use `editor.insertSpaces` and `editor.tabSize`. Set `editor.detectIndentation` to `false` to use them for all files.

## Indent while you type

Enter, closing brackets and moved lines follow the rules of the language. Enter between `{` and `}` opens the block, and Enter in a comment such as `/** */` continues it. **Reindent Lines** and **Reindent Selected Lines** apply the rules to lines that are there already.

[Indentation and brackets](line-commands.md#indentation-and-brackets) has the settings, also for brackets and quotes that get their other half.

## Type over text

Press Insert on Windows and Linux or ⌥⌘O on macOS for overtype mode. Each character then replaces the next one, up to the end of the line. The status bar shows **OVR**. Click it or press the key again to go back.

Enter and new pairs such as `()` still insert. Pasted text replaces as much as it is long, unless `editor.overtypeOnPaste` is `false`. The cursor is a block in this mode. `editor.overtypeCursorStyle` chooses another shape.
