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

| `editor.lineNumbers` | What you see |
| --- | --- |
| `on` | The number of each line |
| `relative` | How far each line is from the cursor |
| `interval` | Every tenth line, the last one and the one with the cursor |
| `off` | Nothing |

 `editor.lineNumbersMinChars` keeps space for that many digits, so that code does not move when a file grows.

If a file ends with a line break, its empty last line has a number. Set `editor.renderFinalNewline` to `off` to hide the number, or to `dimmed` to make it faint. On Linux it is faint by default.

Set `editor.glyphMargin` to `false` to remove the column for [breakpoints](debugging.md). You can still set them with F9.

## Names in the minimap

The [minimap](minimap.md) beside the text shows the names of regions, such as `// #region Parser`, and of comments with a mark:

```js
// MARK: Parser
// MARK: - Printer
```

A dash in front of a name draws a line above it.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.minimap.showRegionSectionHeaders` | `true` | Shows the names of regions |
| `editor.minimap.showMarkSectionHeaders` | `true` | Shows comments with a mark |
| `editor.minimap.markSectionHeaderRegex` | | What a mark looks like. The group `label` is the name, and `separator` draws a line. |
| `editor.minimap.sectionHeaderFontSize` | `9` | Size of the names, from 4 to 32 pixels |
| `editor.minimap.sectionHeaderLetterSpacing` | `1` | Space between their letters, up to 5 pixels |
| `editor.minimap.autohide` | `none` | `mouseover` hides the minimap until the mouse is there. `scroll` hides it until the text scrolls. |

A hidden minimap keeps its room, so the text does not move.

## New files

An empty new file says how to choose its language. The hint goes when you type or press Escape. Its last link turns it off for good, and so does `workbench.editor.empty.hint` with the value `hidden`.

Once a new file has a language, you get what you know from other files before you save it:

- Suggestions, parameters, hovers and links.
- Definitions, references and renaming, with the view below a line.
- Problems, quick fixes and formatting.
- Colors, hints and lines that extensions add to the text.
- **Outline**, and breadcrumbs if you turn on `breadcrumbs.showInUntitledFiles`.

JavaScript, TypeScript, JSON, CSS and HTML work without an extension. The same features work in files that an extension fetches from elsewhere, for example from a server or an archive. Some extensions only work with files on your disk.

## Folded code

Arrows to fold code appear while the mouse is beside the text. Folded code always keeps its arrow. Click the dots at the end of a folded line to open it.

- Click an arrow with Shift, or with the middle button, to fold only what is inside. The next click folds the code itself too, and one more unfolds everything.
- Click it with Alt (⌥ on macOS) to fold everything beside this code, but not what is around it. If some of it is folded, the click unfolds it.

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
| `editor.cursorBlinking` | `blink` | What it does while you don't type. `smooth` and `phase` let it fade, `expand` changes its size, and `solid` keeps it visible. In a file that you can't change, it always stays visible. |
| `editor.cursorSmoothCaretAnimation` | `off` | `on` lets the cursor glide to its new place. `explicit` does so only when you move it, not while you type. |

The cursor does not glide if your system asks for reduced motion.

## Control characters

Some characters tell a terminal what to do, such as the one before a color in a log. Others change the direction of text. They have no shape, so the editor shows a red label in their place: `␛` for Escape, or `[U+202E]` for the character that turns text around. It also stops these characters from turning the text on the screen.

Set `editor.renderControlCharacters` to `false` to hide the labels, or use **View › Editor Appearance › Render Control Characters**. Only the first 10,000 in a file have a label.

## Unusual line ends

A few characters end a line for some programs but not for others: Line Separator (`U+2028`) and Paragraph Separator (`U+2029`). This editor and most compilers do not start a new line there. If a file has such a character, the editor asks whether to remove it. **Ignore** leaves the file alone until you close it.

Set `editor.unusualLineTerminators` to `auto` to remove them without a question, or to `off` to keep them.

## Long lines

Press Alt+Z to continue long lines in the next row, or to stop doing so. This changes one file, in all its editors, until you close it. For all files, or for one language, use the setting:

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.wordWrap` | `off` | `on` wraps lines at the edge of the editor. `wordWrapColumn` and `bounded` wrap them at a column |
| `editor.wordWrapColumn` | `80` | This column |
| `editor.wrappingIndent` | `same` | `same` starts the next rows below the first letter of the line, `none` starts them at the left edge |
| `editor.wordWrapIndicator` | `false` | Shows an arrow at the end of each row that goes on in the next one |

If the editor is narrower than the column, lines wrap at its edge with both values. If the setting is `off` and you turn wrapping on for one file with Alt+Z, they wrap at the edge, too. The next rows of a line that starts with tabs always begin at the left edge. In a [notebook](notebooks.md#long-cells), Alt+Z changes one cell. The texts of Markdown cells wrap unless you set `editor.wordWrap` for `[markdown]`.

Lines with more than about 10,000 characters have no colors, because this would take too long. Other lines of the file keep theirs. For languages from extensions, you can set a lower limit with `editor.maxTokenizationLineLength`. Rest the mouse on such a line to see why it has no colors.

## Characters that look like others

Some letters of other alphabets look exactly like English ones, and some characters cannot be seen at all. In code they cause errors that are hard to find, or hide what the code does. The editor puts a box around them.

A letter has no box if the rest of its word belongs to another alphabet, or if it is usual in the language of your system. Rest the mouse on a box to read which character it is. **Adjust settings** there lists ways to remove the box: allow this character, allow the letters of a language, or turn off this kind of box.

A file with more than 1,000 such characters has a bar at the top instead of boxes. Its link turns off this kind of box in all files. If you only close the bar, it comes back the next time you go to the file.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.unicodeHighlight.ambiguousCharacters` | `true` | Marks characters that look like others |
| `editor.unicodeHighlight.invisibleCharacters` | `true` | Marks characters that nobody can see, other than usual spaces and tabs |
| `editor.unicodeHighlight.nonBasicASCII` | `inUntrustedWorkspace` | Marks everything that is not an English letter, a digit or a usual sign |
| `editor.unicodeHighlight.includeComments` | `inUntrustedWorkspace` | Also marks characters in comments |
| `editor.unicodeHighlight.includeStrings` | `true` | Also marks characters in strings |
| `editor.unicodeHighlight.allowedCharacters` | `{}` | Characters without a box, such as `{ "×": true }` |
| `editor.unicodeHighlight.allowedLocales` | `{ "_os": true, "_vscode": true }` | Languages whose letters have no box, such as `ru` or `ja`. `_os` is the language of your system. |

`inUntrustedWorkspace` means only in Restricted Mode, so code from people you don't know gets a closer look. `true` and `false` turn the setting on or off everywhere.

Themes can choose the colors `editorUnicodeHighlight.border` and `editorUnicodeHighlight.background`.

## What extensions add

Extensions can color words and lines, draw boxes around them, and show short texts or pictures next to them. Some use this to say who changed a line. All of this follows your text while you type, but it is no part of the file: you can't select it, and copies leave it out.

Rest the mouse on a word or a text that an extension has marked to read what it says about it. Links in this card can open files or run commands of the extension.

Pictures beside the line numbers are in the column for breakpoints, so `editor.glyphMargin` hides them too. If a line has both, the pictures get a column of their own.

Extensions can do the same wherever a text is on the screen: in the cells of notebooks, on both sides of comparisons (also of staged and committed versions, and in comparisons of several files), in the small editor of a peek, in the output, and in the results of a Search Editor. They can also select something there and scroll to it.

Right-click a line number for breakpoints and for what extensions can do with this line. The line gets selected if nothing in it is. Some extensions also show buttons over the lower right corner of a text, or of each side of a comparison. Others add ways to share something to **File > Share**, and ways to copy something to **Edit > Copy As**. **Copy As** is only there while an extension has something in it.

Extensions can't hide text of the file, move its letters closer together or show it in another font or size. Pictures from the internet are not loaded.

## Problems in your code

Wavy lines mark problems. Unused code is faded, and names that you should not use any more are struck out. This works in JavaScript and TypeScript, and in every language whose extension reports it.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.renderValidationDecorations` | `editable` | `on` also underlines problems in files you cannot change, `off` never does |
| `editor.showUnused` | `true` | Fades unused code |
| `editor.showDeprecated` | `true` | Strikes out outdated names |

These settings change only the editor. The [Problems panel](problems.md) lists the problems either way, but not code that is only unused or outdated.
