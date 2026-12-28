# Fonts

Choose the font, its weight and its size for every place that shows code. Open Settings and search for **font**.

## Choose a font

`editor.fontFamily` is a list of names, separated by commas. Put quotes around a name that contains a comma. The first font that is installed is used. The others fill in characters that it lacks.

```json
{
  "editor.fontFamily": "'Cascadia Code', Consolas, monospace",
  "[markdown]": { "editor.fontFamily": "Georgia" }
}
```

Terminals, the Debug Console and notebooks follow the editor unless you give them a font of their own.

Web pages that extensions show get the editor's font through `--vscode-editor-font-family` and similar variables.

After you install a font, restart Code GPUI to use it.

## Join letters

Some fonts draw `=>` or `!=` as one sign. Set `editor.fontLigatures` to `true` to see it. To choose single features of a font, list them as in CSS:

```json
"editor.fontLigatures": "'calt' off, 'ss01', 'zero'"
```

Terminals have their own setting, `terminal.integrated.fontLigatures.enabled`.

## Put space between letters

`editor.letterSpacing` adds pixels between the letters of editors, such as `0.5` or `2`. A number below 0 moves them together. The smallest is `-5` and the largest `20`.

## Make the text larger for now

**Increase Editor Font Size**, **Decrease Editor Font Size** and **Reset Editor Font Size** change all editors of the window until you close it. To make everything larger, [zoom the window](window.md#zoom-the-window).

## Zoom with the mouse wheel

Turn on `editor.mouseWheelZoom`, then hold Ctrl and turn the wheel to resize the text of all editors in the window. On macOS, hold Command.

With `terminal.integrated.mouseWheelZoom` the same works in terminals. This changes `terminal.integrated.fontSize`, so the size stays after a restart. **Terminal: Increase Font Size**, **Decrease Font Size** and **Reset Font Size** do it from the Command Palette.

## Settings

Sizes are in pixels.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.fontFamily` | Consolas, Menlo or Droid Sans Mono | Font of editors |
| `editor.fontSize` | `13` | The size in pixels |
| `editor.lineHeight` | `0` | `0` chooses the height for the font. Up to 8 it is a multiple of the size, such as `1.5`, and from 8 on it is in pixels |
| `editor.letterSpacing` | `0` | Pixels between letters |
| `editor.fontWeight` | `normal` | `bold` or a number from 100 to 900 |
| `editor.fontVariations` | `false` | A weight of a variable font, such as `'wght' 450` |
| `editor.codeLensFontFamily` | empty | Font of the links above code. Empty means the font of the window. |
| `editor.codeLensFontSize` | `0` | Their size. With 0 it is 90% of the editor's. |
| `editor.inlayHints.fontFamily`, `editor.inlayHints.fontSize` | empty, `0` | Font and size of inlay hints. Empty and 0 mean those of the editor. |
| `editor.inlineSuggest.fontFamily` | `default` | Font of the grey text that extensions suggest at the cursor. `default` means that of the editor. |
| `terminal.integrated.fontFamily`, `fontSize` | empty, `13` | Font and size of terminals |
| `terminal.integrated.lineHeight` | `1`, on Linux `1.1` | Row height, as a multiple of the font's |
| `terminal.integrated.letterSpacing` | `0` | Whole pixels between letters |
| `terminal.integrated.fontWeight`, `fontWeightBold` | `normal`, `bold` | Weight of usual and of bold text |
| `terminal.integrated.fontLigatures.featureSettings` | `"calt" on` | Features that are on when ligatures are |
| `debug.console.fontFamily`, `fontSize`, `lineHeight` | `default`, `12`, `0` | Debug Console |
| `notebook.output.fontFamily`, `fontSize`, `lineHeight` | empty, `0`, `0` | Text that a cell prints. A row height below 9 is a multiple. |
| `notebook.markup.fontFamily`, `fontSize` | empty, `0` | Formatted text in Markdown cells and outputs. With 0 its size is 120% of the editor's. |
| `notebook.markdown.lineHeight` | `0` | Row height of that text |
| `scm.inputFontFamily`, `scm.inputFontSize` | `default`, `13` | Commit messages. `editor` means the font of the editor. |

The `editor` settings can differ by language.

## Limits

- Of the axes of a variable font, only the weight can change.
- Grey text at the cursor has the size of the code next to it. Only suggestions of extensions can have another font, not what the list of suggestions shows there.
- Markdown cells of a notebook show their source, so they use the editor's font.
