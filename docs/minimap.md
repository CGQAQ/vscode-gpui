# Minimap, Sticky Scroll and guides

These parts of the editor help you to see where you are in a file. All of them can be set for one language, too. The [guide to lines, numbers and cursor](line-display.md) has the rest.

## Minimap

The minimap at the right of the text shows the whole file in small. Click it to go to a place, drag the light area, or turn the wheel over it. It marks the selection, the cursor, problems and [changed lines](changed-lines.md). **View: Toggle Minimap** hides it, Ctrl+K Shift+M on Windows and Linux and ⌘K ⇧M on macOS.

| Setting | What it does |
| --- | --- |
| `editor.minimap.enabled` | `false` hides it |
| `editor.minimap.side` | `left` or `right` |
| `editor.minimap.size` | `proportional` scrolls with long files, `fit` makes them small enough, and `fill` always uses the whole height |
| `editor.minimap.showSlider` | `always` keeps the light area visible, `mouseover` doesn't |
| `editor.minimap.scale` | The size of its characters, from 1 to 3 |
| `editor.minimap.maxColumn` | How many characters of a line it shows |
| `editor.minimap.renderCharacters` | `false` draws blocks instead of characters |

It can also show [the names of regions](line-display.md#names-in-the-minimap). Files over 512 KiB have no colors in it. Comparisons and notebooks don't have this minimap.

## Sticky Scroll

While you scroll through a long function, its first line stays at the top, and so do the lines of the blocks around it. Click one to go to the letter under the mouse. Hold Shift to see where its block ends, and click to go there. With ⌘ on macOS or Ctrl elsewhere, a click on an underlined name goes to its definition. The arrow folds the block, and a right click can turn these lines off.

**View: Focus Editor Sticky Scroll** moves the keyboard to these lines. Up and Down choose one, Enter goes there and Escape goes back. **View: Toggle Editor Sticky Scroll** turns this off.

| Setting | What it does |
| --- | --- |
| `editor.stickyScroll.enabled` | `false` turns it off |
| `editor.stickyScroll.maxLineCount` | How many lines can stay, from 1 to 20. The default is 5. They never take more than a quarter of the editor |
| `editor.stickyScroll.defaultModel` | Where the blocks come from: the symbols of the language (`outlineModel`), its folding (`foldingProviderModel`) or the indentation (`indentationModel`). If one has nothing, the next is used |
| `editor.stickyScroll.scrollWithEditor` | `false` keeps the lines in place when you scroll to the side |

## Indentation guides

Thin lines show which lines belong to a block. The one around the cursor is brighter.

| Setting | What it does |
| --- | --- |
| `editor.guides.indentation` | `false` hides them |
| `editor.guides.highlightActiveIndentation` | `false` gives all of them the same color. `always` marks the block also beside [the lines of brackets](brackets.md#connect-a-pair-with-a-line) |

For a color for each level, set `editorIndentGuide.background1` to `background6` and `editorIndentGuide.activeBackground1` to `activeBackground6` in [`workbench.colorCustomizations`](themes.md#change-colors). Deeper levels start with the first color again.

In very long blocks, the editor looks at 2,048 lines above and below. Lines with more than 4,096 spaces in front have no guides.

## Spaces and tabs

**View → Appearance → Render Whitespace** chooses which spaces and tabs have a mark. The setting is `editor.renderWhitespace`.

| Value | Marks |
| --- | --- |
| `selection` | Those in selected text. This is the default |
| `boundary` | All but single spaces between words |
| `trailing` | Those at the end of a line |
| `all`, `none` | All, or none |

The theme color is `editorWhitespace.foreground`.

## Rulers

`editor.rulers` draws lines at columns. A ruler can have its own color:

```json
"editor.rulers": [80, { "column": 120, "color": "#ff880080" }]
```

The others have the color `editorRuler.foreground` of the theme.
