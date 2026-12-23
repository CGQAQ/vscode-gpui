# Lines, numbers and cursor

Choose what an editor shows behind your code and beside it. Open Settings and search for the names below. The settings apply to files, separate windows and, for the most part, notebook cells. You can also choose them for one language.

## Current line

A frame marks the line with the cursor. Your theme can use a background color instead.

| `editor.renderLineHighlight` | Marks |
| --- | --- |
| `line` | The text (default) |
| `gutter` | The space beside it, with the line number |
| `all` | Both |
| `none` | Nothing |

The mark in the text is hidden while you have something selected. Set `editor.renderLineHighlightOnlyWhenFocus` to `true` to mark the line only in the editor you type in. Notebook cells always do that.

## Line numbers

`editor.lineNumbers` turns numbers off or counts from the cursor. `editor.lineNumbersMinChars` keeps space for that many digits, so that code does not move when a file grows.

If a file ends with a line break, its empty last line has a number. Set `editor.renderFinalNewline` to `off` to hide the number, or to `dimmed` to make it faint. On Linux it is faint by default.

Set `editor.glyphMargin` to `false` to remove the column for breakpoints. You can still set breakpoints with F9.

## Folded code

Arrows to fold code appear while the mouse is beside the text. Folded code always keeps its arrow. Click the dots at the end of a folded line to open it.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.showFoldingControls` | `mouseover` | `always` shows every arrow, `never` hides them all |
| `editor.foldingHighlight` | `true` | Gives folded lines another background |
| `editor.foldingImportsByDefault` | `false` | Folds the imports of a file when you open it. The extension for its language must report them. |
| `editor.unfoldOnClickAfterEndOfLine` | `false` | Opens folded code with a click anywhere behind its line |

## Cursor

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.cursorStyle` | `line` | Shape of the cursor |
| `editor.cursorWidth` | `0` | Width of a `line` cursor in pixels. `0` uses the usual width. |
| `editor.cursorHeight` | `0` | Height of a line cursor in pixels. `0` is the whole line. |
| `editor.cursorBlinking` | `blink` | How it blinks. `solid` keeps it visible. |
| `editor.cursorSmoothCaretAnimation` | `off` | `on` lets the cursor glide to its new place. `explicit` does so only when you move it, not while you type. |

The cursor does not glide if your system asks for reduced motion.

## Problems in your code

Wavy lines mark problems. Unused code is faded, and names that you should not use any more are struck out. This works in JavaScript and TypeScript, and in every language whose extension reports it.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.renderValidationDecorations` | `editable` | `on` also underlines problems in files you cannot change, `off` never does |
| `editor.showUnused` | `true` | Fades unused code |
| `editor.showDeprecated` | `true` | Strikes out outdated names |

These settings change only the editor. The Problems panel lists the problems either way, but not code that is only unused or outdated.
