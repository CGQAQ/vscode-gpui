# Scrolling

Choose how fast editors, lists and terminals scroll, and how much space stays around your text and cursor. Open Settings and search for **scroll**.

## Mouse wheel

Hold Alt while you turn the wheel to scroll five times as fast. Editors, lists and terminals each have three settings:

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.mouseWheelScrollSensitivity` | `1` | Multiplies the distance. A negative number reverses the direction. |
| `editor.fastScrollSensitivity` | `5` | Multiplies it again while you hold Alt |
| `editor.smoothScrolling` | `false` | Animates the wheel, the scroll commands, and the text that follows the cursor |

For lists and trees, the names start with `workbench.list.`. For terminals, they start with `terminal.integrated.`.

A trackpad scrolls editors in one direction at a time. Set `editor.scrollPredominantAxis` to `false` to move diagonally.

On Linux, text stops as soon as your fingers leave the trackpad. Set `editor.inertialScroll` to `true`, and it goes on for a moment. Other systems do this by themselves.

There is no animation if your system asks for reduced motion.

## Space around the cursor

`editor.cursorSurroundingLines` keeps that many lines visible above and below the cursor. A click does not move the text. Set `editor.cursorSurroundingLinesStyle` to `all` to keep the lines visible after a click, too.

A file that opens at a certain place, for example from a definition, a problem or a failed test, shows that line in the middle of the editor. If the line is visible already, the text stays where it is.

While Sticky Scroll is on, there are always enough lines for its headers.

## Space around the text

The last line can move up to the top of the editor. Set `editor.scrollBeyondLastLine` to `false` to stop when it reaches the bottom.

`editor.padding.top` and `editor.padding.bottom` add space in pixels. The space at the top stays there while you scroll. The space at the bottom is rounded up to whole lines, and it matters only if the editor does not scroll beyond the last line.

## Scroll bars

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.scrollbar.vertical`, `horizontal` | `auto` | `visible` always shows the bar, `hidden` never does |
| `editor.scrollbar.verticalScrollbarSize` | `14` | Width in pixels |
| `editor.scrollbar.horizontalScrollbarSize` | `12` | Height in pixels |
| `editor.scrollbar.scrollByPage` | `false` | A click beside the slider scrolls by a page, not to that place |
| `editor.scrollbar.ignoreHorizontalScrollbarInContentHeight` | `false` | Lets the horizontal bar cover the last line |
| `editor.overviewRulerBorder` | `true` | Draws a line around the marks beside the text |
| `editor.hideCursorInOverviewRuler` | `false` | Removes the mark of the cursor there |

Themes choose the colors with `scrollbarSlider.background`, `scrollbarSlider.hoverBackground`, `scrollbarSlider.activeBackground` and `editorOverviewRuler.border`.

All `editor` settings can differ by language.

## Comparisons

A [comparison](comparisons.md) follows these settings, too. In two columns, each side has a horizontal bar of its own, and both sides move together until the shorter one reaches its end. With `editor.smoothScrolling`, the commands for the next and the previous change scroll there smoothly. The editors of a [merge](merging.md) follow all of the settings.

## Scroll editors together

**View: Toggle Locked Scrolling Across Editors** ties the editors that you see. Scroll one of them, and the others move by the same distance. This helps to compare two files, or two places in one file. An editor that reaches its end waits there until you come back. A comparison moves along if you can edit its modified side.

The status bar shows **Scrolling Locked** in the meantime. Click it to turn this off.

To scroll together only for a moment, [choose a shortcut](../README.md#record-a-keyboard-shortcut) for **View: Hold Locked Scrolling Across Editors**. The command isn't in the Command Palette, because it lasts as long as you hold its keys.

## Limits

- A notebook scrolls like a list, so the wheel follows the settings for lists there. Its cells are as high as their text and have no space of their own. VS Code does the same.
- Web pages that extensions show scroll by themselves.
- `editor.scrollBeyondLastColumn` has no effect.
