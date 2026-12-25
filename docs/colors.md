# Colors

A small box in front of a color in the text shows how it looks. Use it to pick another color.

## Pick a color

Rest the mouse on the box or on the color, or click the box. The color picker opens:

- The large area makes the color paler or darker.
- The first strip makes it transparent. The second strip changes the hue.
- Click the left part of the top row for another way to write the color, such as `rgb(255, 102, 51)`, `hsl(15, 100%, 60%)` or `#ff6633`.
- Click the right part of the top row to go back to the color that you started with.

The text changes as soon as you release the mouse button. Each change is one **Undo**. Press **Esc** or click in the text to close the picker.

You can also press **⌘K** then **⌘I** on macOS or **Ctrl+K** then **Ctrl+I** elsewhere while the cursor is in a color.

## Add a color anywhere

Choose **Show or Focus Standalone Color Picker** in the Command Palette. A color picker opens at the cursor. If the cursor is in a color, the picker starts with that color and **Replace** changes it. Elsewhere, **Insert** writes the new color at every cursor.

Choose the command again to move the keyboard into the picker. **Enter** then writes the color. **Esc** closes the picker.

## Which colors have a box

Language extensions know the colors of their files. In other files, colors that are written as in CSS have a box: `#f63`, `#ff6633`, `#ff663380`, `rgb(255, 102, 51)`, `rgba(255, 102, 51, 0.5)` and `hsl(15, 100%, 60%)`.

| Setting | Effect |
| --- | --- |
| `editor.colorDecorators` | Set to `false` to hide the boxes |
| `editor.colorDecoratorsActivatedOn` | What opens the picker with the mouse: `clickAndHover`, `hover` or `click` |
| `editor.colorDecoratorsLimit` | How many colors of a file have a box. It is 500 at first |
| `editor.defaultColorDecorators` | `auto` finds colors as in CSS only in files whose colors no extension knows, `always` in all files, `never` in none |

In a comparison, only a modified side that you can edit has boxes. Cells of [notebooks](notebooks.md) have them like files.

## Use other keys

Search for `color picker` in Keyboard Shortcuts to give the commands keys. In a `when` clause, `standaloneColorPickerVisible` is true while the picker at the cursor is open and `standaloneColorPickerFocused` while it has the keyboard.
